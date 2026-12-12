use super::Rect;
use std::ffi::c_void;
use std::{io, mem, ptr, slice};

type Handle = *mut c_void;

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    pixels_per_meter_x: i32,
    pixels_per_meter_y: i32,
    used_colors: u32,
    important_colors: u32,
    colors: [u32; 1],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(source: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn DeleteObject(object: Handle) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        pixels: *mut Handle,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        output_precision: u32,
        clip_precision: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn GdiFlush() -> i32;
    fn GetTextExtentPoint32W(dc: Handle, text: *const u16, count: i32, size: *mut Size) -> i32;
}

#[repr(C)]
#[derive(Default)]
struct Size {
    width: i32,
    height: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut Rect, flags: u32) -> i32;
}

#[derive(Default)]
struct TextDc {
    dc: Handle,
    bitmap: Handle,
    font: Handle,
}

impl Drop for TextDc {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}

impl TextDc {
    fn select(&self, object: Handle) -> io::Result<()> {
        if object.is_null() {
            return Err(io::Error::last_os_error());
        }
        if unsafe { SelectObject(self.dc, object) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub(crate) fn system_text_mask(
    text: &str,
    face: &str,
    font_pixels: i32,
    width: i32,
    height: i32,
    caret: Option<usize>,
) -> io::Result<Vec<u8>> {
    let mut surface = TextDc {
        dc: unsafe { CreateCompatibleDC(ptr::null_mut()) },
        ..TextDc::default()
    };
    if surface.dc.is_null() {
        return Err(io::Error::last_os_error());
    }
    let info = BitmapInfo {
        size: (mem::size_of::<BitmapInfo>() - mem::size_of::<u32>()) as u32,
        width,
        height: -height, // top-down DIB
        planes: 1,
        bit_count: 32,
        compression: 0,
        image_size: 0,
        pixels_per_meter_x: 0,
        pixels_per_meter_y: 0,
        used_colors: 0,
        important_colors: 0,
        colors: [0],
    };
    let mut pixels = ptr::null_mut();
    surface.bitmap =
        unsafe { CreateDIBSection(surface.dc, &info, 0, &mut pixels, ptr::null_mut(), 0) };
    surface.select(surface.bitmap)?;
    if pixels.is_null() {
        return Err(io::Error::other("GDI returned no bitmap data"));
    }

    let count = width as usize * height as usize;
    unsafe { ptr::write_bytes(pixels.cast::<u32>(), 0, count) };
    let face: Vec<_> = face.encode_utf16().take(31).chain([0]).collect();
    surface.font = unsafe {
        CreateFontW(
            -font_pixels,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            4,
            0,
            face.as_ptr(),
        )
    }; // DEFAULT_CHARSET, ANTIALIASED_QUALITY
    surface.select(surface.font)?;

    let prefix = caret.map(|caret| {
        text[..text.floor_char_boundary(caret)]
            .encode_utf16()
            .count()
    });
    let text: Vec<_> = text.encode_utf16().collect();
    let text_count = i32::try_from(text.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut caret_size = Size::default();
    if let Some(prefix) = prefix.filter(|prefix| *prefix != 0)
        && unsafe {
            GetTextExtentPoint32W(surface.dc, text.as_ptr(), prefix as i32, &mut caret_size)
        } == 0
    {
        return Err(io::Error::other("GDI could not measure the text caret"));
    }
    let caret_width = (font_pixels / 14).clamp(1, 3).min(width);
    let scroll = caret_size.width.saturating_sub(width - caret_width).max(0);
    let mut rect = Rect {
        left: -scroll,
        right: width,
        bottom: height,
        ..Rect::default()
    };
    let flags = 0x0004 | 0x0020 | 0x0800; // VCENTER | SINGLELINE | NOPREFIX
    let flags = if caret.is_none() {
        flags | 0x8000
    } else {
        flags
    }; // END_ELLIPSIS
    let drawn = unsafe {
        SetBkMode(surface.dc, 1); // TRANSPARENT
        SetTextColor(surface.dc, 0x00ff_ffff);
        let drawn = text.is_empty()
            || DrawTextW(surface.dc, text.as_ptr(), text_count, &mut rect, flags) != 0;
        let flushed = GdiFlush();
        drawn && flushed != 0
    };
    if !drawn {
        return Err(io::Error::other("GDI could not draw the text"));
    }
    let pixels = unsafe { slice::from_raw_parts(pixels.cast::<u32>(), count) };
    let mut mask: Vec<_> = pixels.iter().map(|pixel| (*pixel & 0xff) as u8).collect();
    if caret.is_some() {
        let x = caret_size
            .width
            .saturating_sub(scroll)
            .clamp(0, width - caret_width) as usize;
        let length = font_pixels.min(height);
        let top = (height - length) / 2;
        for row in top..top + length {
            let start = row as usize * width as usize + x;
            mask[start..start + caret_width as usize].fill(255);
        }
    }
    Ok(mask)
}
