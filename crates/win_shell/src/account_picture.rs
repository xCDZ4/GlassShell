//! Read-only access to the signed-in Windows user's account picture.
//!
//! Resolution order:
//! 1. `FOLDERID_AccountPictures` / `%APPDATA%\Microsoft\Windows\AccountPictures` file whose
//!    stem matches the current user SID (`<SID>.jpg|png|bmp`).
//! 2. Most recently modified image file in that same folder.
//!
//! Images are decoded through WIC to premultiplied 32bpp BGRA and downscaled to <= 256px.
//! No files are created, no registry is read, and no file path is logged.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, GENERIC_READ, HANDLE, HLOCAL};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, IWICPalette,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{
    FOLDERID_AccountPictures, FOLDERID_Public, FOLDERID_RoamingAppData, SHGetKnownFolderPath,
    KF_FLAG_DEFAULT,
};

const MAX_ACCOUNT_PICTURE_SIDE: u32 = 256;
const MAX_SOURCE_SIDE: u32 = 4096;

fn known_folder_path(folder: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None)
            .ok()
            .map(|pw| {
                let s = pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
                PathBuf::from(s)
            })
    }
}

fn current_user_sid_string() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let result = (|| -> Option<String> {
            let mut len = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
            if len == 0 {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                len,
                &mut len,
            )
            .ok()?;
            let tu = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut sid_ptr = PWSTR(std::ptr::null_mut());
            ConvertSidToStringSidW(tu.User.Sid, &mut sid_ptr).ok()?;
            let s = sid_ptr.to_string().ok();
            let _ = LocalFree(HLOCAL(sid_ptr.0 as *mut core::ffi::c_void));
            s
        })();
        let _ = CloseHandle(token);
        result
    }
}

fn account_picture_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut add = |dir: PathBuf| {
        if dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    if let Some(dir) = known_folder_path(&FOLDERID_AccountPictures) {
        add(dir);
    }
    if let Some(roaming) = known_folder_path(&FOLDERID_RoamingAppData)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
    {
        add(roaming
            .join("Microsoft")
            .join("Windows")
            .join("AccountPictures"));
    }
    if let Some(public) = known_folder_path(&FOLDERID_Public)
        .or_else(|| std::env::var_os("PUBLIC").map(PathBuf::from))
    {
        add(public.join("AccountPictures"));
    }
    dirs
}

fn is_picture_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "bmp"
            )
        })
        .unwrap_or(false)
}

fn pick_in_sid_folder(dir: &Path) -> Option<PathBuf> {
    let mut images = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_file() && is_picture_file(&path) {
            images.push(path);
        }
    }
    const PREFERRED_SUFFIXES: [&str; 6] = [
        "-image448.",
        "-image240.",
        "-image192.",
        "-image424.",
        "-image208.",
        "-image96.",
    ];
    for suffix in PREFERRED_SUFFIXES {
        if let Some(found) = images.iter().find(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_ascii_lowercase().contains(suffix))
                .unwrap_or(false)
        }) {
            return Some(found.clone());
        }
    }
    images
        .into_iter()
        .max_by_key(|path| fs::metadata(path).and_then(|m| m.modified()).ok())
}

/// Picks the account picture file for `sid` in `dir`. Windows 10/11 stores the user's picture in
/// `<dir>\\<SID>\\{GUID}-Image<size>.<ext>` (Public\\AccountPictures); older layouts keep
/// `<SID>.<ext>` directly or nested. Pure filesystem read (no Windows APIs), unit-tested.
fn pick_account_picture_file(dir: &Path, sid: &str) -> Option<PathBuf> {
    if !sid.is_empty() {
        let sid_dir = dir.join(sid);
        if sid_dir.is_dir() {
            if let Some(found) = pick_in_sid_folder(&sid_dir) {
                return Some(found);
            }
        }
    }

    fn walk(
        dir: &Path,
        sid_lower: &str,
        depth: u32,
        visited: &mut usize,
        sid_match: &mut Option<PathBuf>,
        newest: &mut Option<(SystemTime, PathBuf)>,
    ) {
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            if *visited >= 256 {
                return;
            }
            *visited += 1;
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if depth > 0 && !ft.is_symlink() {
                    walk(&path, sid_lower, depth - 1, visited, sid_match, newest);
                }
                continue;
            }
            if !path.is_file() || !is_picture_file(&path) {
                continue;
            }
            if !sid_lower.is_empty() && sid_match.is_none() {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if stem == sid_lower {
                    *sid_match = Some(path.clone());
                }
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if newest.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                *newest = Some((modified, path));
            }
        }
    }
    let mut sid_match = None;
    let mut newest = None;
    let mut visited = 0usize;
    walk(
        dir,
        &sid.to_lowercase(),
        2,
        &mut visited,
        &mut sid_match,
        &mut newest,
    );
    sid_match.or_else(|| newest.map(|(_, p)| p))
}

/// Box-filter downscale for premultiplied BGRA pixels (linear-safe under averaging).
fn downscale_bgra(src_w: u32, src_h: u32, src: &[u8], max_side: u32) -> (u32, u32, Vec<u8>) {
    if src_w == 0 || src_h == 0 || (src_w <= max_side && src_h <= max_side) {
        return (src_w, src_h, src.to_vec());
    }
    let longest = src_w.max(src_h) as f32;
    let scale = max_side as f32 / longest;
    let dw = ((src_w as f32 * scale).round() as u32).max(1);
    let dh = ((src_h as f32 * scale).round() as u32).max(1);
    let mut out = vec![0u8; (dw as usize).saturating_mul(dh as usize).saturating_mul(4)];
    for dy in 0..dh {
        let y0 = dy * src_h / dh;
        let y1 = (((dy + 1) * src_h / dh).max(y0 + 1)).min(src_h);
        for dx in 0..dw {
            let x0 = dx * src_w / dw;
            let x1 = (((dx + 1) * src_w / dw).max(x0 + 1)).min(src_w);
            let (mut sb, mut sg, mut sr, mut sa, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * src_w + x) as usize).saturating_mul(4);
                    if i + 3 < src.len() {
                        sb += src[i] as u32;
                        sg += src[i + 1] as u32;
                        sr += src[i + 2] as u32;
                        sa += src[i + 3] as u32;
                        n += 1;
                    }
                }
            }
            let n = n.max(1);
            let o = ((dy * dw + dx) as usize).saturating_mul(4);
            if o + 3 < out.len() {
                out[o] = (sb / n) as u8;
                out[o + 1] = (sg / n) as u8;
                out[o + 2] = (sr / n) as u8;
                out[o + 3] = (sa / n) as u8;
            }
        }
    }
    (dw, dh, out)
}

unsafe fn decode_bgra_file(path: &Path, max_source_side: u32) -> Option<(u32, u32, Vec<u8>)> {
    let com_initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
    let result = (|| -> Option<(u32, u32, Vec<u8>)> {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wide = HSTRING::from(path.as_os_str());
        let decoder = factory
            .CreateDecoderFromFilename(&wide, None, GENERIC_READ, WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )
            .ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        converter.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > max_source_side || h > max_source_side {
            return None;
        }
        let stride = w.checked_mul(4)?;
        let total = (stride as usize).checked_mul(h as usize)?;
        let mut buf = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .ok()?;
        Some((w, h, buf))
    })();
    if com_initialized {
        CoUninitialize();
    }
    result
}

/// Returns the signed-in user's account picture as premultiplied BGRA (`width`, `height`,
/// pixels), downscaled to at most 256px on its longest side. Returns `None` when the account
/// has no picture or the file cannot be decoded (callers fall back to a vector avatar).
pub fn current_user_account_picture() -> Option<(u32, u32, Vec<u8>)> {
    let dirs = account_picture_dirs();
    let sid = current_user_sid_string().unwrap_or_default();
    let file = dirs
        .iter()
        .find_map(|dir| pick_account_picture_file(dir, &sid))?;
    let (w, h, bgra) = unsafe { decode_bgra_file(&file, MAX_SOURCE_SIDE)? };
    if w > MAX_ACCOUNT_PICTURE_SIDE || h > MAX_ACCOUNT_PICTURE_SIDE {
        let (dw, dh, out) = downscale_bgra(w, h, &bgra, MAX_ACCOUNT_PICTURE_SIDE);
        Some((dw, dh, out))
    } else {
        Some((w, h, bgra))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glassshell-account-pic-test-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_pic(path: &Path, bytes: &[u8]) {
        let mut f = fs::File::create(path).unwrap();
        f.write_all(bytes).unwrap();
        f.flush().unwrap();
    }

    #[test]
    fn picks_sid_file_regardless_of_recency() {
        let dir = temp_dir("sid");
        write_pic(&dir.join("S-1-5-21-9.png"), b"other");
        std::thread::sleep(Duration::from_millis(20));
        write_pic(&dir.join("s-1-5-21-42.jpg"), b"sid");
        let picked = pick_account_picture_file(&dir, "S-1-5-21-42").unwrap();
        assert_eq!(picked.file_name().unwrap(), "s-1-5-21-42.jpg");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_preferred_image_in_public_sid_folder_across_dirs() {
        let roaming = temp_dir("roaming-empty");
        let public = temp_dir("public");
        let sid = "S-1-5-21-42";
        let sid_dir = public.join(sid);
        fs::create_dir_all(&sid_dir).unwrap();
        write_pic(&sid_dir.join("{GUID}-Image448.jpg"), b"448");
        std::thread::sleep(Duration::from_millis(25));
        write_pic(&sid_dir.join("{GUID}-Image32.jpg"), b"32");
        let dirs = [roaming.clone(), public.clone()];
        let picked = dirs
            .iter()
            .find_map(|dir| pick_account_picture_file(dir, sid))
            .unwrap();
        assert_eq!(picked.file_name().unwrap(), "{GUID}-Image448.jpg");
        let _ = fs::remove_dir_all(&roaming);
        let _ = fs::remove_dir_all(&public);
    }

    #[test]
    fn picks_sid_file_inside_nested_sid_folder() {
        let dir = temp_dir("nested");
        let nested = dir.join("S-1-5-21-42");
        fs::create_dir_all(&nested).unwrap();
        write_pic(&nested.join("S-1-5-21-42.png"), b"sid");
        write_pic(&dir.join("newer.bmp"), b"newer");
        let picked = pick_account_picture_file(&dir, "S-1-5-21-42").unwrap();
        assert_eq!(picked, nested.join("S-1-5-21-42.png"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn falls_back_to_newest_image_and_ignores_other_files() {
        let dir = temp_dir("newest");
        write_pic(&dir.join("old.png"), b"1");
        let old = fs::File::options()
            .write(true)
            .open(dir.join("old.png"))
            .unwrap();
        old.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000))
            .unwrap();
        write_pic(&dir.join("notes.txt"), b"ignore");
        write_pic(&dir.join("new.bmp"), b"2");
        let new_f = fs::File::options()
            .write(true)
            .open(dir.join("new.bmp"))
            .unwrap();
        new_f
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(2_000))
            .unwrap();
        let picked = pick_account_picture_file(&dir, "S-1-5-21-42").unwrap();
        assert_eq!(picked.file_name().unwrap(), "new.bmp");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_or_missing_dir_returns_none() {
        let dir = temp_dir("empty");
        assert!(pick_account_picture_file(&dir, "S-1-5-21-42").is_none());
        assert!(pick_account_picture_file(&dir.join("does-not-exist"), "S-1-5-21-42").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn downscale_limits_longest_side_and_averages_pixels() {
        // 4x2 fully opaque white-ish pixels -> 2x1
        let src = vec![200u8; 4 * 2 * 4];
        let (w, h, out) = downscale_bgra(4, 2, &src, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out.len(), 2 * 4);
        assert_eq!(&out[..4], &[200, 200, 200, 200]);
        // Symmetric 4x4: each output pixel is the average of a 2x2 block.
        let mut src4 = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                let i = (y * 4 + x) * 4;
                src4[i] = 10;
                src4[i + 1] = 20;
                src4[i + 2] = 30;
                src4[i + 3] = 40;
            }
        }
        let (w2, h2, out2) = downscale_bgra(4, 4, &src4, 2);
        assert_eq!((w2, h2), (2, 2));
        assert_eq!(out2.len(), 2 * 2 * 4);
        assert_eq!(&out2[..4], &[10, 20, 30, 40]);
        // Under the limit: unchanged.
        let (w3, h3, _) = downscale_bgra(2, 2, &out2, 256);
        assert_eq!((w3, h3), (2, 2));
    }
}
