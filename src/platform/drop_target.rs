//! Native Win32 OLE IDropTarget for dragging Explorer files directly onto the notch.

use std::sync::Arc;

use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, RevokeDragDrop, CF_HDROP, DROPEFFECT,
    DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

use crate::app_ctx::{AppContext, AppEvent};

#[implement(IDropTarget)]
struct NotchDropTarget {
    ctx: Arc<AppContext>,
    drag_has_files: std::sync::atomic::AtomicBool,
}

impl NotchDropTarget {
    fn has_files(data: &IDataObject) -> bool {
        let fmt = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        unsafe { data.QueryGetData(&fmt).is_ok() }
    }

    fn read_files(data: &IDataObject) -> Vec<String> {
        let fmt = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        unsafe {
            let Ok(medium) = data.GetData(&fmt) else { return Vec::new() };
            if medium.tymed != TYMED_HGLOBAL.0 as u32 || medium.u.hGlobal.0.is_null() {
                windows::Win32::System::Ole::ReleaseStgMedium(&medium as *const _ as *mut _);
                return Vec::new();
            }
            let hdrop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 { continue; }
                let mut buf = vec![0u16; len as usize + 1];
                let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                if got > 0 {
                    out.push(String::from_utf16_lossy(&buf[..got as usize]));
                }
            }
            windows::Win32::System::Ole::ReleaseStgMedium(&medium as *const _ as *mut _);
            out
        }
    }
}

impl IDropTarget_Impl for NotchDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let ok = pdataobj.as_ref().is_some_and(NotchDropTarget::has_files);
        self.drag_has_files.store(ok, std::sync::atomic::Ordering::Relaxed);
        unsafe {
            *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
        if ok {
            self.ctx.emit(AppEvent::DragHover(true));
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let ok = self.drag_has_files.load(std::sync::atomic::Ordering::Relaxed);
        unsafe {
            *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.drag_has_files.store(false, std::sync::atomic::Ordering::Relaxed);
        self.ctx.emit(AppEvent::DragHover(false));
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.drag_has_files.store(false, std::sync::atomic::Ordering::Relaxed);
        let paths = pdataobj
            .as_ref()
            .map(NotchDropTarget::read_files)
            .unwrap_or_default();
        self.ctx.emit(AppEvent::DragHover(false));
        if !paths.is_empty() {
            self.ctx.emit(AppEvent::Drop(paths));
            unsafe { *pdweffect = DROPEFFECT_COPY; }
        } else {
            unsafe { *pdweffect = DROPEFFECT_NONE; }
        }
        Ok(())
    }
}

pub fn register(hwnd: windows::Win32::Foundation::HWND, ctx: Arc<AppContext>) {
    let target: IDropTarget = NotchDropTarget { ctx, drag_has_files: std::sync::atomic::AtomicBool::new(false) }.into();
    unsafe {
        let _ = RegisterDragDrop(hwnd, &target);
    }
}

pub fn unregister(hwnd: windows::Win32::Foundation::HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}
