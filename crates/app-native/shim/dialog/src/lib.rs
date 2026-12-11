//! The file and folder dialogs the shared commands open (`app.dialog().file()...blocking_pick_file()`), with the
//! Windows common item dialog owned by the native window. Like in Tauri, the blocking calls must not run on the
//! window's own thread: the native interface calls those commands from a worker.

use std::path::{Path, PathBuf};
use tauri::AppHandle;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;

pub trait DialogExt {
    fn dialog(&self) -> Dialog;
}

impl DialogExt for AppHandle {
    fn dialog(&self) -> Dialog {
        Dialog { hwnd: self.hwnd() }
    }
}

pub struct Dialog {
    hwnd: Option<isize>,
}

impl Dialog {
    pub fn file(&self) -> FileDialogBuilder {
        FileDialogBuilder { hwnd: self.hwnd, filters: Vec::new(), dir: None }
    }
}

pub struct FileDialogBuilder {
    hwnd: Option<isize>,
    filters: Vec<(String, Vec<String>)>,
    dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct FilePath(PathBuf);

impl FilePath {
    pub fn into_path(self) -> Result<PathBuf, std::io::Error> {
        Ok(self.0)
    }
}

impl std::fmt::Display for FilePath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.display())
    }
}

impl FileDialogBuilder {
    pub fn add_filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
        self.filters.push((name.into(), extensions.iter().map(|e| e.to_string()).collect()));
        self
    }

    pub fn set_directory(mut self, dir: impl AsRef<Path>) -> Self {
        self.dir = Some(dir.as_ref().to_path_buf());
        self
    }

    pub fn blocking_pick_file(self) -> Option<FilePath> {
        self.show(false).map(FilePath)
    }

    pub fn blocking_pick_folder(self) -> Option<FilePath> {
        self.show(true).map(FilePath)
    }

    fn show(self, folder: bool) -> Option<PathBuf> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut opts = d.GetOptions().ok()?;
            opts |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
            opts |= if folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST };
            let _ = d.SetOptions(opts);
            // the strings live until Show returns
            let texts: Vec<(HSTRING, HSTRING)> = self
                .filters
                .iter()
                .map(|(name, exts)| (HSTRING::from(name.as_str()), HSTRING::from(exts.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"))))
                .collect();
            if !folder && !texts.is_empty() {
                let specs: Vec<COMDLG_FILTERSPEC> = texts.iter().map(|(n, s)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(s.as_ptr()) }).collect();
                let _ = d.SetFileTypes(&specs);
            }
            if let Some(dir) = self.dir.as_ref().filter(|d| d.is_dir()) {
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                    let _ = d.SetFolder(&item);
                }
            }
            let owner = self.hwnd.map(|h| HWND(h as *mut _));
            d.Show(owner).ok()?;
            let item = d.GetResult().ok()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = name.to_string().ok();
            CoTaskMemFree(Some(name.0 as *const _));
            path.map(PathBuf::from)
        }
    }
}
