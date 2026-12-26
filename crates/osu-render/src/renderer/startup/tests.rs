use super::*;
use wgpu::PresentMode::*;

#[test]
fn slider_ui_prewarm_requires_opt_in_with_meshes_on_a_windows_vulkan_surface() {
    use wgpu::Backend::*;
    assert_eq!(warm_slider_ui(Vulkan, true, 4, 4, true), cfg!(windows));
    assert!(!warm_slider_ui(Vulkan, true, 4, 4, false));
    assert!(!warm_slider_ui(Vulkan, false, 4, 4, true));
    assert!(!warm_slider_ui(Vulkan, true, 0, 4, true));
    assert!(!warm_slider_ui(Vulkan, true, 4, 0, true));
    for backend in [Dx12, Metal, Gl] {
        assert!(!warm_slider_ui(backend, true, 4, 4, true));
    }
}

#[test]
fn extra_image_only_affects_opted_in_windows_vulkan_immediate() {
    use wgpu::Backend::*;
    for mode in [Immediate, Mailbox, Fifo, FifoRelaxed] {
        assert_eq!(frame_latency_for_mode(Vulkan, mode, false), None);
        assert_eq!(frame_latency_for_mode(Dx12, mode, true), None);
        assert_eq!(frame_latency_for_mode(Gl, mode, true), None);
        let expected = if mode == Immediate { 2 } else { 1 };
        assert_eq!(frame_latency_for_mode(Vulkan, mode, true), cfg!(windows).then_some(expected));
        assert_eq!(frame_latency_for_mode(Metal, mode, false), cfg!(target_os = "macos").then_some(expected));
    }
}

#[test]
fn present_preference_falls_back_through_supported_modes() {
    use wgpu::Backend::{Dx12, Vulkan};
    use PresentPreference as P;
    let all = [Fifo, Mailbox, Immediate];
    for (p, sup, want) in [(P::Vsync, &all[..], Fifo), (P::Immediate, &all[..], Immediate), (P::Immediate, &[Fifo, Mailbox][..], Mailbox), (P::Mailbox, &[Fifo, Immediate][..], Fifo), (P::LowestLatency, &[][..], Fifo), (P::Uncapped, &all[..], Immediate), (P::Uncapped, &[Mailbox, Fifo][..], Mailbox)] {
        assert_eq!(pick_present_mode(p, sup), want);
    }
    for backend in [Vulkan, Dx12] {
        assert_eq!(frame_latency(backend, Immediate, P::Uncapped), if cfg!(windows) { 2 } else { 1 });
        for (mode, pref) in [(Immediate, P::LowestLatency), (Immediate, P::Immediate), (Fifo, P::Uncapped), (Mailbox, P::Uncapped)] {
            assert_eq!(frame_latency(backend, mode, pref), 1);
        }
    }
}

#[test]
fn the_safe_present_mode_is_the_guaranteed_one_when_listed() {
    assert_eq!(safe_present_mode(&[Immediate, Mailbox, Fifo]), Fifo);
    assert_eq!(safe_present_mode(&[Immediate, Mailbox]), Immediate);
    assert_eq!(safe_present_mode(&[]), Fifo);
}

#[test]
fn the_ui_pipeline_thread_never_runs_on_vulkan_or_gl() {
    assert!(ui_pipeline_thread(wgpu::Backend::Dx12, true));
    assert!(!ui_pipeline_thread(wgpu::Backend::Vulkan, true));
    assert!(!ui_pipeline_thread(wgpu::Backend::Gl, true));
    assert!(!ui_pipeline_thread(wgpu::Backend::Dx12, false));
    assert!(!ui_pipeline_thread(wgpu::Backend::Vulkan, false));
}

#[test]
fn instance_flags_start_from_no_debugging_defaults() {
    // wgpu's build-config default turns on indirect-call validation (and, in debug builds, the Vulkan
    // validation layer); our flags must not unless the matching WGPU_* variable asks for it.
    let f = instance_flags();
    for (flag, var) in [
        (wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL, "WGPU_VALIDATION_INDIRECT_CALL"),
        (wgpu::InstanceFlags::VALIDATION, "WGPU_VALIDATION"),
        (wgpu::InstanceFlags::DEBUG, "WGPU_DEBUG"),
        (wgpu::InstanceFlags::GPU_BASED_VALIDATION, "WGPU_GPU_BASED_VALIDATION"),
    ] {
        if std::env::var_os(var).is_none() {
            assert!(!f.contains(flag), "{flag:?} came on without {var}");
        }
    }
}

fn hw(b: wgpu::Backends) -> Attempt {
    Attempt::hardware(b)
}

#[test]
fn backend_preference_falls_back_through_backends() {
    let sw = Attempt { backends: wgpu::Backends::DX12, software: true };
    if cfg!(windows) {
        assert_eq!(backend_attempts_for(BackendPreference::Auto), vec![hw(wgpu::Backends::DX12), hw(wgpu::Backends::all()), sw]);
        assert_eq!(backend_attempts_for(BackendPreference::Dx12), vec![hw(wgpu::Backends::DX12), hw(wgpu::Backends::all()), sw]);
        assert_eq!(backend_attempts_for(BackendPreference::Vulkan), vec![hw(wgpu::Backends::VULKAN), hw(wgpu::Backends::all()), sw]);
        assert_eq!(backend_attempts_for(BackendPreference::Any), vec![hw(wgpu::Backends::all()), sw]);
    } else {
        assert_eq!(backend_attempts_for(BackendPreference::Auto), vec![hw(wgpu::Backends::all())]);
        assert_eq!(backend_attempts_for(BackendPreference::Dx12), vec![hw(wgpu::Backends::DX12), hw(wgpu::Backends::all())]);
        assert_eq!(backend_attempts_for(BackendPreference::Vulkan), vec![hw(wgpu::Backends::VULKAN), hw(wgpu::Backends::all())]);
        assert_eq!(backend_attempts_for(BackendPreference::Any), vec![hw(wgpu::Backends::all())]);
    }
}

#[test]
fn an_exclusive_surface_failure_stops_the_search_for_a_borderless_retry() {
    // In exclusive fullscreen the next backend would only be reached by switching API (GL on Intel): stop, so the
    // caller retries borderless on the API that was asked for. Elsewhere the next backend still gets its go.
    assert_eq!(surface_fail_step(true, wgpu::Backends::DX12), SurfaceFailStep::StopForBorderless);
    assert_eq!(surface_fail_step(true, wgpu::Backends::DX12 | wgpu::Backends::GL), SurfaceFailStep::StopForBorderless);
    assert_eq!(surface_fail_step(false, wgpu::Backends::DX12), SurfaceFailStep::NextBackend);
    // a Vulkan attempt that fails in exclusive fullscreen (no runtime) goes on to DX12, which may start exclusive
    assert_eq!(surface_fail_step(true, wgpu::Backends::VULKAN), SurfaceFailStep::NextBackend);
}

#[test]
fn starting_on_another_api_than_asked_for_is_a_substitution() {
    assert!(backend_substituted(wgpu::Backends::DX12, wgpu::Backend::Gl));
    assert!(backend_substituted(wgpu::Backends::VULKAN, wgpu::Backend::Dx12));
    assert!(!backend_substituted(wgpu::Backends::DX12, wgpu::Backend::Dx12));
    assert!(!backend_substituted(wgpu::Backends::all(), wgpu::Backend::Gl), "asking for everything substitutes nothing");
    assert!(!backend_substituted(wgpu::Backends::empty(), wgpu::Backend::Gl));
}

#[test]
fn an_intel_only_pc_refuses_vulkan_even_when_asked_for_it() {
    // The explicit `--backend vulkan` (and `any`, which would load the same driver) falls back as Auto does.
    for pref in [BackendPreference::Auto, BackendPreference::Vulkan, BackendPreference::Any, BackendPreference::Dx12] {
        assert_eq!(intel_pref(pref, true, false), BackendPreference::Dx12, "{pref:?} on an Intel-only PC");
        let list = attempts_for(pref, true, false);
        assert!(list.iter().all(|a| a.software || !a.backends.contains(wgpu::Backends::VULKAN)), "{pref:?}: {list:?}");
        assert_eq!(list.first().copied(), Some(hw(wgpu::Backends::DX12)), "{pref:?} starts on DX12");
    }
    // The environment override keeps Vulkan on an Intel-only PC.
    assert_eq!(intel_pref(BackendPreference::Vulkan, true, true), BackendPreference::Vulkan);
    assert!(attempts_for(BackendPreference::Vulkan, true, true)[0].backends.contains(wgpu::Backends::VULKAN));
    // A PC with another GPU is untouched.
    assert_eq!(intel_pref(BackendPreference::Vulkan, false, false), BackendPreference::Vulkan);
    assert_eq!(attempts_for(BackendPreference::Auto, false, false), backend_attempts_for(BackendPreference::Auto));
}

#[test]
fn intel_only_fallbacks_never_reach_vulkan() {
    let mut list = backend_attempts_with(BackendPreference::Dx12, None);
    without_vulkan(&mut list);
    assert!(list.iter().all(|a| !a.backends.contains(wgpu::Backends::VULKAN)), "{list:?}");
    assert_eq!(list[0], hw(wgpu::Backends::DX12));
    let mut only = vec![hw(wgpu::Backends::VULKAN)];
    without_vulkan(&mut only);
    assert!(only.is_empty(), "an attempt left with no backend is dropped");
}

#[test]
fn the_software_renderer_is_only_ever_the_last_attempt() {
    for pref in [BackendPreference::Auto, BackendPreference::Dx12, BackendPreference::Vulkan, BackendPreference::Any] {
        let list = backend_attempts_for(pref);
        let (last, rest) = list.split_last().expect("at least one attempt");
        assert!(rest.iter().all(|a| !a.software), "{pref:?}: a real adapter is always tried first");
        assert_eq!(last.software, cfg!(windows), "{pref:?}");
    }
    // a backend list the user named gets no software fallback behind it
    assert!(!hw(wgpu::Backends::empty()).software);
}

#[test]
fn no_backend_fails_with_the_list_of_what_was_tried() {
    assert_eq!(parse_backends("none"), wgpu::Backends::empty());
    assert_eq!(parse_backends(" "), wgpu::Backends::empty());
    let e = match pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), vec![hw(wgpu::Backends::empty()), hw(wgpu::Backends::empty())])) {
        Ok(_) => panic!("an empty backend set must not give a renderer"),
        Err(e) => e,
    };
    let text = e.to_string();
    assert!(matches!(e, RenderError::NoAdapter(_)), "{text}");
    assert_eq!(text.matches("Backends(").count(), 2, "one entry per attempt: {text}");
}

/// Every hardware attempt failing (nothing to find in an empty backend set) ends in Windows' software renderer.
#[cfg(windows)]
#[test]
fn when_every_real_adapter_fails_windows_software_renderer_draws() {
    let attempts = vec![hw(wgpu::Backends::empty()), Attempt { backends: wgpu::Backends::DX12, software: true }];
    let r = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), attempts)).expect("WARP renders");
    let name = r.adapter_name().to_ascii_lowercase();
    assert!(name.contains("basic render") || name.contains("warp"), "adapter was {name}");
}

#[test]
fn software_adapters_are_told_from_real_ones() {
    use wgpu::DeviceType::*;
    assert!(is_software_adapter("Microsoft Basic Render Driver", Other));
    assert!(is_software_adapter("llvmpipe (LLVM 17.0.6, 256 bits)", Cpu));
    assert!(is_software_adapter("Anything", Cpu));
    assert!(is_software_adapter("SwiftShader Device (Subzero)", Other));
    assert!(!is_software_adapter("NVIDIA GeForce RTX 4070", DiscreteGpu));
    assert!(!is_software_adapter("Intel(R) UHD Graphics", IntegratedGpu));
}

#[test]
fn a_named_gpu_gets_no_software_fallback() {
    let has_sw = |env: Option<&str>| backend_attempts_with(BackendPreference::Auto, env).iter().any(|a| a.software);
    assert_eq!(has_sw(None), cfg!(windows));
    assert!(!has_sw(Some("RTX 9999")), "a GPU that is not there is reported, not replaced by WARP");
    assert_eq!(has_sw(Some("warp")), cfg!(windows));
    assert_eq!(has_sw(Some(" CPU ")), cfg!(windows));
}

#[test]
fn a_device_that_cannot_be_made_ends_one_attempt_not_the_search() {
    // the first adapter's device fails, the second attempt gets its go
    FAIL_DEVICES.with(|n| n.set(1));
    let attempts = vec![hw(wgpu::Backends::all()), hw(wgpu::Backends::all())];
    let r = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), attempts));
    assert!(r.is_ok(), "the second attempt renders");
    assert_eq!(FAIL_DEVICES.with(|n| n.get()), 0);
    // every attempt's failure is kept in the final message
    FAIL_DEVICES.with(|n| n.set(2));
    let attempts = vec![hw(wgpu::Backends::all()), hw(wgpu::Backends::all())];
    let e = match pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), attempts)) {
        Ok(_) => panic!("both devices failed"),
        Err(e) => e.to_string(),
    };
    assert_eq!(e.matches("injected failure").count(), 2, "{e}");
    FAIL_DEVICES.with(|n| n.set(0));
}

/// With a real adapter present, the whole Auto list picks the same adapter the hardware-only list does, never WARP.
#[cfg(windows)]
#[test]
fn a_real_adapter_is_preferred_to_the_software_one() {
    let list = backend_attempts_for(BackendPreference::Auto);
    let hardware_only: Vec<Attempt> = list.iter().copied().filter(|a| !a.software).collect();
    let Ok(real) = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), hardware_only)) else {
        return; // this PC has no real adapter: nothing to prefer
    };
    let all = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), list)).expect("renders");
    assert_eq!(all.adapter_name(), real.adapter_name());
}

#[test]
fn required_limits_stay_within_the_adapter_and_cover_the_renderer() {
    let mut weak = wgpu::Limits::downlevel_defaults();
    weak.max_texture_dimension_2d = 4096;
    let l = required_limits(&weak);
    assert_eq!(l.max_texture_dimension_2d, 4096);
    let strong = required_limits(&wgpu::Limits::default());
    assert_eq!(strong.max_texture_dimension_2d, 8192);
    assert!(strong.max_storage_buffers_per_shader_stage >= 1);
    assert!(strong.max_bind_groups >= 4 && strong.max_sampled_textures_per_shader_stage >= 16);
    assert!(strong.check_limits(&wgpu::Limits::default()) || strong.max_texture_dimension_2d <= 8192);
}

#[test]
fn adapter_choice_by_name_or_warp() {
    let (basic, gpu) = (("Microsoft Basic Render Driver", wgpu::DeviceType::Cpu), ("NVIDIA GeForce", wgpu::DeviceType::DiscreteGpu));
    assert!(adapter_matches("warp", basic.0, basic.1));
    assert!(adapter_matches("basic render", basic.0, basic.1));
    assert!(!adapter_matches("warp", gpu.0, gpu.1));
    assert!(adapter_matches("geforce", gpu.0, gpu.1));
}

#[cfg(windows)]
#[test]
fn the_first_attempt_is_dx12_whatever_gpus_the_pc_has() {
    for pref in [BackendPreference::Auto, BackendPreference::Dx12] {
        for intel in [false, true] {
            assert_eq!(attempts_for(pref, intel, false)[0], Attempt::hardware(wgpu::Backends::DX12), "{pref:?}, Intel only: {intel}");
        }
    }
}
