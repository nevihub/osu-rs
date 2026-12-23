//! Experimental DX12 exclusive presentation. Enter only between frames, after focus.
use super::{Target, configure_checked};
use std::sync::atomic::Ordering::Relaxed;

pub(super) fn enabled(backend: wgpu::Backend) -> bool {
    backend == wgpu::Backend::Dx12 && std::env::var_os("OSU_DXGI_EXCLUSIVE").as_deref() == Some("1".as_ref())
}

pub(super) fn compatible_mode(backend: wgpu::Backend, mode: wgpu::PresentMode) -> wgpu::PresentMode {
    // wgpu-hal DX12 Immediate sets DXGI_PRESENT_ALLOW_TEARING, illegal in exclusive mode.
    // Mailbox uses Present(0, 0) and keeps the same frame latency setting.
    if enabled(backend) && mode == wgpu::PresentMode::Immediate { wgpu::PresentMode::Mailbox } else { mode }
}

fn switch(surface: &wgpu::Surface<'_>, enter: bool) -> Result<(), String> {
    // SAFETY: take a COM reference without destroying any HAL resource. Drop the HAL
    // guard before DXGI can send window messages or wgpu reconfigures its buffers.
    let chain = unsafe { surface.as_hal::<wgpu::hal::api::Dx12>() }
        .and_then(|hal| hal.swap_chain()).ok_or("DX12 swap chain unavailable")?;
    // SAFETY: the window and chain are alive, no acquired frame is held, and DXGI
    // selects the output. The caller reconfigures before the next acquisition.
    unsafe {
        chain.SetFullscreenState(enter, None).map_err(|e| format!("SetFullscreenState({enter}): {e}"))?;
        let mut actual = Default::default();
        chain.GetFullscreenState(Some(&mut actual), None).map_err(|e| format!("GetFullscreenState: {e}"))?;
        eprintln!("DXGI exclusive requested={enter} actual={}", actual.as_bool());
        if actual.as_bool() != enter {
            return Err("DXGI did not complete fullscreen transition".into());
        }
    }
    Ok(())
}

impl Target {
    pub(super) fn sync_exclusive(&self, device: &wgpu::Device) -> Result<(), String> {
        let Self::Window { surface, config, _window: window, exclusive: Some(active) } = self else { return Ok(()) };
        let wanted = window.has_focus() && matches!(window.fullscreen(), Some(winit::window::Fullscreen::Exclusive(_)));
        if active.load(Relaxed) == wanted { return Ok(()); }
        // Keep cleanup armed even if the state query fails after a successful switch.
        if wanted { active.store(true, Relaxed); }
        switch(surface, wanted)?;
        active.store(wanted, Relaxed);
        // DXGI flip-model chains require ResizeBuffers after SetFullscreenState.
        configure_checked(device, surface, config)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if let Self::Window { surface, exclusive: Some(active), .. } = self
            && active.load(Relaxed)
            && let Err(e) = switch(surface, false)
        {
            eprintln!("DXGI exit: {e}");
        }
    }
}
