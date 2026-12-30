//! The icon Windows shows for a type of file, such as "pdf", for the page to show beside its name.
//! Only the ending of the name is used: the downloaded file itself is never opened for this.
//! Without one (and on Linux and macOS) the page draws its own.

/// A PNG picture, or nothing when the system has no icon of its own for this type.
pub fn of(ending: &str) -> Option<Vec<u8>> {
    let known = (1..=10).contains(&ending.len()) && ending.bytes().all(|byte| byte.is_ascii_alphanumeric());
    known.then(|| system(&ending.to_ascii_lowercase())).flatten()
}

#[cfg(not(windows))]
fn system(_: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(windows)]
fn system(ending: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::UI::Controls::{ImageList_GetIcon, ILD_TRANSPARENT};
    use windows_sys::Win32::UI::Shell::{SHGetImageList, SHIL_EXTRALARGE};
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
    /// IImageList. An image list of the shell can be used as a plain one too.
    const LIST: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x46eb5926_582e_4017_9fdf_e8998daa0950);
    let place = place(ending)?;
    // The blank sheet that unknown types get says nothing.
    if Some(place) == self::place("byteboostnone") {
        return None;
    }
    unsafe {
        let mut list = std::ptr::null_mut();
        if SHGetImageList(SHIL_EXTRALARGE as i32, &LIST, &mut list) < 0 || list.is_null() {
            return None;
        }
        let icon = ImageList_GetIcon(list as _, place, ILD_TRANSPARENT);
        if icon.is_null() {
            return None;
        }
        let picture = picture(icon);
        DestroyIcon(icon);
        picture
    }
}

/// Where the shell keeps the icon of a type.
#[cfg(windows)]
fn place(ending: &str) -> Option<i32> {
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES};
    let name: Vec<u16> = format!("file.{ending}").encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut about: SHFILEINFOW = std::mem::zeroed();
        let size = std::mem::size_of::<SHFILEINFOW>() as u32;
        let found = SHGetFileInfoW(name.as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut about, size, SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES);
        (found != 0).then_some(about.iIcon)
    }
}

#[cfg(windows)]
unsafe fn picture(icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};
    let mut parts: ICONINFO = std::mem::zeroed();
    if GetIconInfo(icon, &mut parts) == 0 {
        return None;
    }
    let mut about: BITMAP = std::mem::zeroed();
    GetObjectW(parts.hbmColor as _, std::mem::size_of::<BITMAP>() as i32, &mut about as *mut BITMAP as *mut _);
    let (width, height) = (about.bmWidth, about.bmHeight);
    let screen = GetDC(std::ptr::null_mut());
    let read = |bitmap: HBITMAP| {
        let mut bytes = vec![0u8; (width * height * 4) as usize];
        let mut form: BITMAPINFO = std::mem::zeroed();
        form.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // from the top down
            biPlanes: 1,
            biBitCount: 32,
            ..std::mem::zeroed()
        };
        (GetDIBits(screen, bitmap, 0, height as u32, bytes.as_mut_ptr() as *mut _, &mut form, DIB_RGB_COLORS) == height).then_some(bytes)
    };
    let sane = (1..=256).contains(&width) && (1..=256).contains(&height);
    let both = if sane { read(parts.hbmColor).zip(read(parts.hbmMask)) } else { None };
    ReleaseDC(std::ptr::null_mut(), screen);
    DeleteObject(parts.hbmColor as _);
    DeleteObject(parts.hbmMask as _);
    let (mut colours, mask) = both?;
    // Old icons say what is see-through in a second picture only.
    let old = colours.chunks_exact(4).all(|dot| dot[3] == 0);
    for (dot, hidden) in colours.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
        dot.swap(0, 2);
        if old {
            dot[3] = if hidden[0] == 0 { 255 } else { 0 };
        }
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(width as u32, height as u32, colours)?.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_plain_endings_are_looked_up() {
        for odd in ["", "..", "a/b", "a\\b", "exe ", "é", "abcdefghijk"] {
            assert!(super::of(odd).is_none(), "{odd}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn known_types_have_a_picture_and_unknown_ones_do_not() {
        // The app does this on its main thread.
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(std::ptr::null(), 2) };
        let text = super::of("TXT").unwrap();
        let picture = image::load_from_memory(&text).unwrap().into_rgba8();
        assert!(picture.width() >= 32 && picture.pixels().any(|dot| dot[3] == 0) && picture.pixels().any(|dot| dot[3] == 255));
        assert_ne!(super::of("exe").unwrap(), text);
        assert!(super::of("qqzzqq").is_none());
    }
}
