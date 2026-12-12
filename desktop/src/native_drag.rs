//! Glissement Windows CF_HDROP. Les chemins réseau restent des chemins : aucun fichier n'est copié.

#[cfg(windows)]
mod windows_drag {
    use std::mem::{size_of, ManuallyDrop};
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::core::{implement, Error, HSTRING, Result, HRESULT};
    use windows::Win32::Foundation::{BOOL, GlobalFree, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
        DV_E_FORMATETC, E_INVALIDARG, E_NOTIMPL, E_POINTER, OLE_E_ADVISENOTSUPPORTED, S_FALSE, S_OK};
    use windows::Win32::System::Com::{DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IDataObject,
        IDataObject_Impl, IAdviseSink, IEnumFORMATETC, IEnumFORMATETC_Impl, IEnumSTATDATA,
        STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{CF_HDROP, DoDragDrop, DROPEFFECT, DROPEFFECT_COPY,
        IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize};
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::DROPFILES;

    fn unsupported() -> Error { Error::new(DV_E_FORMATETC, HSTRING::new()) }

    fn format() -> FORMATETC {
        FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0 as u32,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    fn accepts(request: *const FORMATETC) -> bool {
        let Some(request) = (unsafe { request.as_ref() }) else { return false };
        request.cfFormat == CF_HDROP.0 && request.dwAspect == DVASPECT_CONTENT.0 as u32
            && request.tymed & TYMED_HGLOBAL.0 as u32 != 0
    }

    #[implement(IEnumFORMATETC)]
    struct Formats { position: AtomicUsize }

    #[allow(non_snake_case)]
    impl IEnumFORMATETC_Impl for Formats {
        fn Next(&self, count: u32, output: *mut FORMATETC, fetched: *mut u32) -> Result<()> {
            if output.is_null() || (count != 1 && fetched.is_null()) {
                return Err(Error::new(E_POINTER, HSTRING::new()));
            }
            let available = count > 0 && self.position.swap(1, Ordering::SeqCst) == 0;
            unsafe {
                if !fetched.is_null() { *fetched = u32::from(available); }
                if available { *output = format(); }
            }
            if available && count == 1 { Ok(()) } else { Err(Error::new(S_FALSE, HSTRING::new())) }
        }
        fn Skip(&self, count: u32) -> Result<()> {
            let available = count == 0 || self.position.swap(1, Ordering::SeqCst) == 0 && count == 1;
            if available { Ok(()) } else { Err(Error::new(S_FALSE, HSTRING::new())) }
        }
        fn Reset(&self) -> Result<()> { self.position.store(0, Ordering::SeqCst); Ok(()) }
        fn Clone(&self) -> Result<IEnumFORMATETC> {
            Ok(Formats { position: AtomicUsize::new(self.position.load(Ordering::SeqCst)) }.into())
        }
    }

    #[implement(IDataObject)]
    struct Files { paths: Vec<PathBuf> }

    impl Files {
        fn global_paths(&self) -> Result<windows::Win32::Foundation::HGLOBAL> {
            let mut names = Vec::<u16>::new();
            for path in &self.paths {
                names.extend(path.as_os_str().encode_wide());
                names.push(0);
            }
            names.push(0);
            let bytes = size_of::<DROPFILES>() + names.len() * size_of::<u16>();
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes)? };
            let memory = unsafe { GlobalLock(handle) };
            if memory.is_null() {
                unsafe { let _ = GlobalFree(handle); }
                return Err(Error::new(E_POINTER, HSTRING::new()));
            }
            unsafe {
                let header = memory.cast::<DROPFILES>();
                *header = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: BOOL(1), ..Default::default() };
                ptr::copy_nonoverlapping(names.as_ptr().cast::<u8>(),
                    memory.cast::<u8>().add(size_of::<DROPFILES>()), names.len() * size_of::<u16>());
                // GlobalUnlock renvoie FALSE lorsque le dernier verrou est relâché.
                let _ = GlobalUnlock(handle);
            }
            Ok(handle)
        }
    }

    #[allow(non_snake_case)]
    impl IDataObject_Impl for Files {
        fn GetData(&self, request: *const FORMATETC) -> Result<STGMEDIUM> {
            if !accepts(request) { return Err(unsupported()); }
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: self.global_paths()? },
                pUnkForRelease: ManuallyDrop::new(None),
            })
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> { Err(unsupported()) }
        fn QueryGetData(&self, request: *const FORMATETC) -> HRESULT {
            if accepts(request) { S_OK } else { DV_E_FORMATETC }
        }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, output: *mut FORMATETC) -> HRESULT {
            if !output.is_null() { unsafe { (*output).ptd = ptr::null_mut(); } }
            E_NOTIMPL
        }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
            Err(Error::new(E_NOTIMPL, HSTRING::new()))
        }
        fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
            if direction != DATADIR_GET.0 as u32 { return Err(Error::new(E_INVALIDARG, HSTRING::new())); }
            Ok(Formats { position: AtomicUsize::new(0) }.into())
        }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Option<&IAdviseSink>) -> Result<u32> {
            Err(Error::new(OLE_E_ADVISENOTSUPPORTED, HSTRING::new()))
        }
        fn DUnadvise(&self, _: u32) -> Result<()> { Err(Error::new(OLE_E_ADVISENOTSUPPORTED, HSTRING::new())) }
        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> { Err(Error::new(OLE_E_ADVISENOTSUPPORTED, HSTRING::new())) }
    }

    #[implement(IDropSource)]
    struct Source;

    #[allow(non_snake_case)]
    impl IDropSource_Impl for Source {
        fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
            if escape.as_bool() { DRAGDROP_S_CANCEL }
            else if (keys & MK_LBUTTON) == MODIFIERKEYS_FLAGS(0) { DRAGDROP_S_DROP }
            else { S_OK }
        }
        fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT { DRAGDROP_S_USEDEFAULTCURSORS }
    }

    struct OleGuard;
    impl Drop for OleGuard { fn drop(&mut self) { unsafe { OleUninitialize(); } } }

    pub fn start(paths: &[PathBuf]) -> anyhow::Result<()> {
        anyhow::ensure!(!paths.is_empty(), "aucun fichier à glisser");
        unsafe { OleInitialize(None)?; }
        let _ole = OleGuard;
        let data: IDataObject = Files { paths: paths.to_vec() }.into();
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT::default();
        let result = unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) };
        if result.is_err() { anyhow::bail!("Windows a refusé le glisser-déposer ({result:?})"); }
        Ok(())
    }
}

#[cfg(windows)]
pub use windows_drag::start;

#[cfg(not(windows))]
pub fn start(_: &[std::path::PathBuf]) -> anyhow::Result<()> {
    anyhow::bail!("Glisser-déposer disponible uniquement sous Windows")
}
