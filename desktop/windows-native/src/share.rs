//! Windows' own Share sheet (Mail, Teams, Nearby sharing, …) for a file
//! the Share menu just saved, as Android's share sheet and macOS's
//! NSSharingServicePicker.

use std::cell::RefCell;
use std::path::Path;
use windows::core::{Interface, Ref, HSTRING};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows_collections::IIterable;

thread_local! {
    /// The window's manager and its handler, replaced on each share.
    static ACTIVE: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) };
}

/// Open the Share sheet for `path` over `hwnd`.
pub fn file(hwnd: windows_sys::Win32::Foundation::HWND, path: &Path) -> windows::core::Result<()> {
    let window = HWND(hwnd);
    let interop = windows::core::factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(window)? };
    let source = HSTRING::from(path.as_os_str());
    // Fail here, not in the sheet, when the saved copy is gone.
    StorageFile::GetFileFromPathAsync(&source)?.join()?;
    let title = HSTRING::from(path.file_name().unwrap_or_default().to_string_lossy().as_ref());
    let handler = TypedEventHandler::new(move |_: Ref<DataTransferManager>, args: Ref<DataRequestedEventArgs>| {
        let request = args.ok()?.Request()?;
        let data = request.Data()?;
        data.Properties()?.SetTitle(&title)?;
        let file = StorageFile::GetFileFromPathAsync(&source)?.join()?;
        let items: IIterable<IStorageItem> = vec![Some(file.cast::<IStorageItem>()?)].into();
        data.SetStorageItemsReadOnly(&items)?;
        Ok(())
    });
    ACTIVE.with(|active| -> windows::core::Result<()> {
        if let Some((old, token)) = active.borrow_mut().take() {
            let _ = old.RemoveDataRequested(token);
        }
        let token = manager.DataRequested(&handler)?;
        active.replace(Some((manager, token)));
        Ok(())
    })?;
    unsafe { interop.ShowShareUIForWindow(window) }
}
