//! Imita un juego para probar el overlay: una ventana que se repinta con cada API gráfica.
//! `pantalla API MODO SEGUNDOS [MONITOR] [--activar] [--ritmo] [--escena] [--caja X Y ANCHO ALTO]`
//! API: d3d11, d3d12, vulkan, opengl. MODO: ventana, sin-bordes, exclusiva (solo d3d11).
//! `--ritmo` (solo d3d11): sin sincronía vertical, entre 110 y 155 FPS y con un tirón de vez en cuando.
//! `--escena` (solo d3d11): en vez de un color liso, un paisaje en movimiento, para las grabaciones.
//! `--caja`: sin bordes y justo en ese sitio.

use ash::{khr, vk};
use std::{
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::{Fxc::D3DCompile, *},
            Direct3D11::*,
            Direct3D12::*,
            Dxgi::{Common::*, *},
            Gdi::*,
            OpenGL::*,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Interface, PCSTR, Result, s, w},
};

static SYNC: AtomicU32 = AtomicU32::new(1);

/// Pinta un fotograma de un color y lo presenta.
type Paint = Box<dyn FnMut([f32; 4]) -> Result<()>>;

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

unsafe extern "system" fn add(m: HMONITOR, _: HDC, r: *mut RECT, p: LPARAM) -> BOOL {
    unsafe { (*(p.0 as *mut Vec<(HMONITOR, RECT)>)).push((m, *r)) };
    true.into()
}

fn swap_desc(buffers: u32, effect: DXGI_SWAP_EFFECT, size: (u32, u32)) -> DXGI_SWAP_CHAIN_DESC1 {
    DXGI_SWAP_CHAIN_DESC1 {
        Width: size.0,
        Height: size.1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: buffers,
        SwapEffect: effect,
        Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH.0 as u32,
        ..Default::default()
    }
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let code = include_str!("escena.hlsl");
    let mut out = None;
    unsafe {
        D3DCompile(code.as_ptr().cast(), code.len(), None, None, None, entry, target, 0, 0, &mut out, None)?;
        let b = out.ok_or(E_FAIL)?;
        Ok(std::slice::from_raw_parts(b.GetBufferPointer().cast(), b.GetBufferSize()).to_vec())
    }
}

/// Deja lista la escena. Lo devuelto la dibuja sobre el destino que haya puesto.
unsafe fn landscape(dev: &ID3D11Device, size: (u32, u32)) -> Result<impl FnMut(&ID3D11DeviceContext) + use<>> {
    unsafe {
        let (mut vs, mut ps, mut cb) = (None, None, None);
        dev.CreateVertexShader(&compile(s!("vs"), s!("vs_5_0"))?, None, Some(&mut vs))?;
        dev.CreatePixelShader(&compile(s!("ps"), s!("ps_5_0"))?, None, Some(&mut ps))?;
        let desc =
            D3D11_BUFFER_DESC { ByteWidth: 16, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        dev.CreateBuffer(&desc, None, Some(&mut cb))?;
        let cb = cb.ok_or(E_FAIL)?;
        let start = Instant::now();
        let (w, h) = (size.0 as f32, size.1 as f32);
        Ok(move |c: &ID3D11DeviceContext| {
            let data = [w, h, start.elapsed().as_secs_f32(), 0.0];
            c.UpdateSubresource(&cb, 0, None, data.as_ptr().cast(), 0, 0);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w, Height: h, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(vs.as_ref(), None);
            c.PSSetShader(ps.as_ref(), None);
            c.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            c.Draw(3, 0);
        })
    }
}

unsafe fn d3d11(h: HWND, size: (u32, u32), exclusive: bool, scene: bool) -> Result<Paint> {
    unsafe {
        let (mut dev, mut ctx) = (None, None);
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        let kind = D3D_DRIVER_TYPE_HARDWARE;
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )?;
        let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.unwrap(), ctx.unwrap());
        let f: IDXGIFactory2 = dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
        // El modo antiguo, sin «flip», es el que usan los juegos con pantalla exclusiva de verdad.
        // La escena también: así la compone Windows y no toma el control del monitor.
        let effect = if exclusive || scene { DXGI_SWAP_EFFECT_DISCARD } else { DXGI_SWAP_EFFECT_FLIP_DISCARD };
        let swap = f.CreateSwapChainForHwnd(&dev, h, &swap_desc(2, effect, size), None, None)?;
        if exclusive {
            swap.SetFullscreenState(true, None)?;
            swap.ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH)?;
        }
        struct Leave(IDXGISwapChain1);
        impl Drop for Leave {
            // DXGI exige salir de pantalla completa antes de soltarla.
            fn drop(&mut self) {
                let _ = unsafe { self.0.SetFullscreenState(false, None) };
            }
        }
        let swap = Leave(swap);
        let mut scene = if scene { Some(landscape(&dev, size)?) } else { None };
        Ok(Box::new(move |c| {
            let b: ID3D11Texture2D = swap.0.GetBuffer(0)?;
            let mut v = None;
            dev.CreateRenderTargetView(&b, None, Some(&mut v))?;
            match &mut scene {
                Some(draw) => {
                    ctx.OMSetRenderTargets(Some(std::slice::from_ref(&v)), None);
                    draw(&ctx);
                }
                None => ctx.ClearRenderTargetView(v.as_ref().unwrap(), &c),
            }
            swap.0.Present(SYNC.load(Relaxed), DXGI_PRESENT(0)).ok()
        }))
    }
}

unsafe fn d3d12(h: HWND, size: (u32, u32)) -> Result<Paint> {
    unsafe {
        let mut dev = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut dev)?;
        let dev: ID3D12Device = dev.unwrap();
        let queue: ID3D12CommandQueue = dev.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
        let f: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let desc = swap_desc(2, DXGI_SWAP_EFFECT_FLIP_DISCARD, size);
        let swap: IDXGISwapChain3 = f.CreateSwapChainForHwnd(&queue, h, &desc, None, None)?.cast()?;
        let heap: ID3D12DescriptorHeap = dev.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
            NumDescriptors: 1,
            ..Default::default()
        })?;
        let alloc: ID3D12CommandAllocator = dev.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList = dev.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)?;
        list.Close()?;
        let fence: ID3D12Fence = dev.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let (event, mut n) = (CreateEventW(None, false, false, None)?, 0);
        Ok(Box::new(move |c| {
            let b: ID3D12Resource = swap.GetBuffer(swap.GetCurrentBackBufferIndex())?;
            let v = heap.GetCPUDescriptorHandleForHeapStart();
            dev.CreateRenderTargetView(&b, None, v);
            alloc.Reset()?;
            list.Reset(&alloc, None)?;
            let go = |from, to| {
                let t = D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: std::mem::transmute_copy(&b),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: from,
                    StateAfter: to,
                };
                list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                    Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                    Anonymous: D3D12_RESOURCE_BARRIER_0 { Transition: std::mem::ManuallyDrop::new(t) },
                    ..Default::default()
                }]);
            };
            go(D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET);
            list.ClearRenderTargetView(v, &c, None);
            go(D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT);
            list.Close()?;
            queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            let r = swap.Present(1, DXGI_PRESENT(0)).ok();
            n += 1;
            queue.Signal(&fence, n)?;
            fence.SetEventOnCompletion(n, event)?;
            WaitForSingleObject(event, 1000);
            r
        }))
    }
}

unsafe fn opengl(h: HWND) -> Result<Paint> {
    unsafe {
        let dc = GetDC(Some(h));
        let p = PIXELFORMATDESCRIPTOR {
            nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
            nVersion: 1,
            dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
            cColorBits: 32,
            ..Default::default()
        };
        SetPixelFormat(dc, ChoosePixelFormat(dc, &p), &p)?;
        wglMakeCurrent(dc, wglCreateContext(dc)?)?;
        if let Some(f) = wglGetProcAddress(windows::core::s!("wglSwapIntervalEXT")) {
            let f: unsafe extern "system" fn(i32) -> BOOL = std::mem::transmute(f);
            let _ = f(1);
        }
        Ok(Box::new(move |c| {
            glClearColor(c[0], c[1], c[2], c[3]);
            glClear(GL_COLOR_BUFFER_BIT);
            SwapBuffers(dc)
        }))
    }
}

unsafe fn vulkan(h: HWND) -> std::result::Result<Paint, Box<dyn std::error::Error>> {
    unsafe {
        let entry = ash::Entry::load()?;
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let ext = [khr::surface::NAME.as_ptr(), khr::win32_surface::NAME.as_ptr()];
        let i = entry.create_instance(
            &vk::InstanceCreateInfo::default().application_info(&app).enabled_extension_names(&ext),
            None,
        )?;
        let module = GetModuleHandleW(None)?;
        let info = vk::Win32SurfaceCreateInfoKHR::default().hinstance(module.0 as isize).hwnd(h.0 as isize);
        let surface = khr::win32_surface::Instance::new(&entry, &i).create_win32_surface(&info, None)?;
        let si = khr::surface::Instance::new(&entry, &i);
        let mut found = None;
        for g in i.enumerate_physical_devices()? {
            for (q, p) in i.get_physical_device_queue_family_properties(g).iter().enumerate() {
                let fits = p.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && si.get_physical_device_surface_support(g, q as u32, surface)?;
                let discrete = i.get_physical_device_properties(g).device_type == vk::PhysicalDeviceType::DISCRETE_GPU;
                if fits && (found.is_none() || discrete) {
                    found = Some((g, q as u32));
                    break;
                }
            }
        }
        let (g, q) = found.ok_or("sin GPU para Vulkan")?;
        let qi = [vk::DeviceQueueCreateInfo::default().queue_family_index(q).queue_priorities(&[1.0])];
        let ext = [khr::swapchain::NAME.as_ptr()];
        let d = i.create_device(
            g,
            &vk::DeviceCreateInfo::default().queue_create_infos(&qi).enabled_extension_names(&ext),
            None,
        )?;
        let queue = d.get_device_queue(q, 0);
        let caps = si.get_physical_device_surface_capabilities(g, surface)?;
        let format = si.get_physical_device_surface_formats(g, surface)?[0];
        let sw = khr::swapchain::Device::new(&i, &d);
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(caps.min_image_count.max(2))
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(caps.current_extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::TRANSFER_DST)
            .pre_transform(caps.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true);
        let chain = sw.create_swapchain(&info, None)?;
        let images = sw.get_swapchain_images(chain)?;
        let reset = vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER;
        let pool =
            d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(q).flags(reset), None)?;
        let cb = d.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1),
        )?[0];
        let fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
        let range =
            vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
        let _keep = (entry, i, si);
        Ok(Box::new(move |c| {
            let _ = &_keep;
            let step = || -> std::result::Result<(), vk::Result> {
                let (n, _) = sw.acquire_next_image(chain, 1_000_000_000, vk::Semaphore::null(), fence)?;
                d.wait_for_fences(&[fence], true, 1_000_000_000)?;
                d.reset_fences(&[fence])?;
                d.begin_command_buffer(cb, &vk::CommandBufferBeginInfo::default())?;
                let go = |from, to| {
                    let all = vk::AccessFlags::MEMORY_WRITE | vk::AccessFlags::MEMORY_READ;
                    let b = vk::ImageMemoryBarrier::default()
                        .image(images[n as usize])
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(all)
                        .dst_access_mask(all)
                        .subresource_range(range);
                    let s = vk::PipelineStageFlags::ALL_COMMANDS;
                    d.cmd_pipeline_barrier(cb, s, s, vk::DependencyFlags::empty(), &[], &[], &[b]);
                };
                let dst = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
                go(vk::ImageLayout::UNDEFINED, dst);
                d.cmd_clear_color_image(cb, images[n as usize], dst, &vk::ClearColorValue { float32: c }, &[range]);
                go(dst, vk::ImageLayout::PRESENT_SRC_KHR);
                d.end_command_buffer(cb)?;
                d.queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&[cb])], vk::Fence::null())?;
                d.queue_wait_idle(queue)?;
                sw.queue_present(queue, &vk::PresentInfoKHR::default().swapchains(&[chain]).image_indices(&[n]))?;
                Ok(())
            };
            step().map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))
        }))
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |i: usize| a.get(i).map(String::as_str).unwrap_or_default();
    let (api, mode, seconds) = (get(0), get(1), get(2).parse::<u64>()?);
    let monitor = get(3).parse::<usize>().unwrap_or(1);
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let mut all: Vec<(HMONITOR, RECT)> = vec![];
        EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut all as isize)).ok()?;
        // El 1 es el principal; los demás, en el orden de Windows.
        all.sort_by_key(|m| (m.1.left, m.1.top) != (0, 0));
        let m = all.get(monitor - 1).ok_or("ese monitor no existe")?.1;
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let name = w!("framelay-pantalla");
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let at = a.iter().position(|x| x == "--caja");
        let own: Vec<i32> = at.map(|i| a[i + 1..].iter().map_while(|x| x.parse().ok()).collect()).unwrap_or_default();
        let (style, x, y, cx, cy) = if let [x, y, w, h] = own[..] {
            (WS_POPUP, x, y, w, h)
        } else if mode == "ventana" {
            (WS_OVERLAPPEDWINDOW, m.left + 200, m.top + 150, 1280, 720)
        } else {
            (WS_POPUP, m.left, m.top, m.right - m.left, m.bottom - m.top)
        };
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), name, name, style, x, y, cx, cy, None, None, Some(module), None)?;
        let activate = a.iter().any(|x| x == "--activar");
        let _ = ShowWindow(h, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if activate {
            let _ = SetForegroundWindow(h);
        }
        let mut r = RECT::default();
        GetClientRect(h, &mut r)?;
        let size = (r.right as u32, r.bottom as u32);
        let mut paint = match api {
            "d3d11" => d3d11(h, size, mode == "exclusiva", a.iter().any(|x| x == "--escena"))?,
            "d3d12" => d3d12(h, size)?,
            "opengl" => opengl(h)?,
            "vulkan" => vulkan(h)?,
            _ => return Err("API desconocida".into()),
        };
        println!("{}", std::process::id());
        let rhythm = a.iter().any(|x| x == "--ritmo");
        SYNC.store(!rhythm as u32, Relaxed);
        let (start, mut msg) = (Instant::now(), MSG::default());
        let (mut n, mut next) = (0u32, Instant::now());
        while start.elapsed() < Duration::from_secs(seconds) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                DispatchMessageW(&msg);
            }
            // Cambia despacio: sin destellos.
            let t = (start.elapsed().as_secs_f32() * 0.5).sin() * 0.05;
            paint([0.10 + t, 0.30, 0.35 - t, 1.0])?;
            if rhythm {
                n += 1;
                let s = start.elapsed().as_secs_f32();
                let fps = 132.0 + 15.0 * (s * 0.42).sin() + 6.0 * (s * 1.3).sin();
                let noise = (n.wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0 - 0.5;
                let long = if n % 397 == 0 || n % 1009 == 0 { 3.6 } else { 1.0 };
                next = next.max(Instant::now() - Duration::from_millis(8))
                    + Duration::from_secs_f32((1.0 + noise * 0.14) * long / fps);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        }
        drop(paint);
    }
    Ok(())
}
