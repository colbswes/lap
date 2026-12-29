use image::RgbImage;
use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_ulong};

#[link(name = "lap_libraw_shim", kind = "static")]
unsafe extern "C" {
    fn lap_jpeg_encode_rgb8(
        rgb_data: *const u8,
        width: u32,
        height: u32,
        quality: c_int,
        out_data: *mut *mut u8,
        out_len: *mut c_ulong,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn lap_jpeg_decode_rgb8(
        file_path: *const c_char,
        target_width: u32,
        target_height: u32,
        out_width: *mut u32,
        out_height: *mut u32,
        out_data: *mut *mut u8,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn lap_jpeg_free_buffer(data: *mut u8);
}

pub fn decode_rgb8_scaled(
    file_path: &str,
    target_width: u32,
    target_height: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    let mut out_data: *mut u8 = std::ptr::null_mut();
    let mut out_width: u32 = 0;
    let mut out_height: u32 = 0;
    let mut err_buf = vec![0 as c_char; 512];

    let c_path = std::ffi::CString::new(file_path).map_err(|e| e.to_string())?;

    let ok = unsafe {
        lap_jpeg_decode_rgb8(
            c_path.as_ptr(),
            target_width,
            target_height,
            &mut out_width,
            &mut out_height,
            &mut out_data,
            err_buf.as_mut_ptr(),
            err_buf.len(),
        )
    };

    if ok == 0 {
        let err = unsafe { CStr::from_ptr(err_buf.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        return Err(if err.is_empty() {
            "libjpeg-turbo decode failed".to_string()
        } else {
            format!("libjpeg-turbo decode failed: {}", err)
        });
    }

    if out_data.is_null() || out_width == 0 || out_height == 0 {
        return Err("libjpeg-turbo returned empty pixels".to_string());
    }

    let bytes = unsafe {
        let len = (out_width as usize) * (out_height as usize) * 3;
        let slice = std::slice::from_raw_parts(out_data, len);
        let result = slice.to_vec();
        lap_jpeg_free_buffer(out_data);
        result
    };

    Ok((bytes, out_width, out_height))
}

pub fn encode_rgb8(rgb: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut out_data: *mut u8 = std::ptr::null_mut();
    let mut out_len: c_ulong = 0;
    let mut err_buf = vec![0 as c_char; 512];

    let ok = unsafe {
        lap_jpeg_encode_rgb8(
            rgb.as_raw().as_ptr(),
            rgb.width(),
            rgb.height(),
            quality as c_int,
            &mut out_data,
            &mut out_len,
            err_buf.as_mut_ptr(),
            err_buf.len(),
        )
    };

    if ok == 0 {
        let err = unsafe { CStr::from_ptr(err_buf.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        return Err(if err.is_empty() {
            "libjpeg-turbo encode failed".to_string()
        } else {
            format!("libjpeg-turbo encode failed: {}", err)
        });
    }

    if out_data.is_null() || out_len == 0 {
        return Err("libjpeg-turbo returned empty JPEG output".to_string());
    }

    let bytes = unsafe {
        let slice = std::slice::from_raw_parts(out_data, out_len as usize);
        let result = slice.to_vec();
        lap_jpeg_free_buffer(out_data);
        result
    };

    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn patch_sos_se_zero(jpeg: &mut [u8]) {
        let mut i = 2;
        while i + 4 <= jpeg.len() {
            if jpeg[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < jpeg.len() && jpeg[i] == 0xFF {
                i += 1;
            }
            if i >= jpeg.len() {
                break;
            }
            let marker = jpeg[i];
            i += 1;
            if marker == 0xD9 || marker == 0xD8 {
                break;
            }
            if i + 2 > jpeg.len() {
                break;
            }
            let len = u16::from_be_bytes([jpeg[i], jpeg[i + 1]]) as usize;
            if marker == 0xDA {
                // SOS header ends with [Ss, Se, Ah/Al]
                assert!(i + len <= jpeg.len() && len >= 5);
                jpeg[i + len - 2] = 0x00; // invalid Se=0 for sequential JPEG
                return;
            }
            i += len;
        }
        panic!("SOS marker not found in JPEG");
    }

    fn insert_extraneous_before_eoi(jpeg: &mut Vec<u8>, count: usize) {
        let eoi = jpeg.len().checked_sub(2).unwrap();
        assert_eq!(&jpeg[eoi..], &[0xFF, 0xD9]);
        jpeg.splice(eoi..eoi, std::iter::repeat(0x42).take(count));
    }

    #[test]
    fn decode_rgb8_scaled_handles_recoverable_warnings() {
        let dir = std::env::temp_dir().join(format!("lap-jpeg-warn-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let pixels = RgbImage::from_pixel(32, 24, Rgb([40, 120, 200]));
        let base = encode_rgb8(&pixels, 85).unwrap();

        let mut bad_sos = base.clone();
        patch_sos_se_zero(&mut bad_sos);
        let bad_sos_path = dir.join("bad_sos.jpg");
        std::fs::write(&bad_sos_path, &bad_sos).unwrap();

        let mut extra_eoi = base;
        insert_extraneous_before_eoi(&mut extra_eoi, 128);
        let extra_eoi_path = dir.join("extra_eoi.jpg");
        std::fs::write(&extra_eoi_path, &extra_eoi).unwrap();

        let (rgb1, w1, h1) = decode_rgb8_scaled(bad_sos_path.to_str().unwrap(), 32, 24).unwrap();
        assert_eq!((w1, h1, rgb1.len()), (32, 24, 32 * 24 * 3));

        let (rgb2, w2, h2) = decode_rgb8_scaled(extra_eoi_path.to_str().unwrap(), 32, 24).unwrap();
        assert_eq!((w2, h2, rgb2.len()), (32, 24, 32 * 24 * 3));

        let invalid_path = dir.join("invalid.jpg");
        std::fs::write(&invalid_path, b"not a jpeg").unwrap();
        let err = decode_rgb8_scaled(invalid_path.to_str().unwrap(), 32, 24).unwrap_err();
        assert!(err.contains("libjpeg-turbo decode failed:"), "unexpected error: {err}");

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn decode_rgb8_scaled_suppresses_libjpeg_stderr_warnings() {
        let exe = std::env::current_exe().unwrap();
        let output = std::process::Command::new(exe)
            .args([
                "t_jpeg::tests::decode_rgb8_scaled_handles_recoverable_warnings",
                "--exact",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "child test failed: {:?}", output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.is_empty(),
            "expected no libjpeg warnings on stderr, got: {stderr}"
        );
    }
}
