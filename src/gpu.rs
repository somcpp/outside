//! Draws a list of quads to a click-through window with per-pixel alpha.
use windows::core::{s, Interface, Result};
use windows::Win32::Foundation::{BOOL, HWND, TRUE};
use windows::Win32::Graphics::Direct3D::{Fxc::D3DCompile, *};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::{Common::*, *};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Quad { pub p: [f32; 2], pub s: [f32; 2], pub rot: f32, pub kind: f32, pub seed: f32, pub extra: f32, pub c: [f32; 4] }

pub const MAX: usize = 6000;

pub struct Gpu {
    ctx: ID3D11DeviceContext,
    dev: ID3D11Device,
    swap: Option<IDXGISwapChain1>,
    #[cfg_attr(not(feature = "snapshot"), allow(dead_code))]
    target: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    items: ID3D11Buffer,
    consts: ID3D11Buffer,
    size: (u32, u32),
    _comp: Option<(IDCompositionDevice, IDCompositionTarget, IDCompositionVisual)>,
}

fn compile(entry: windows::core::PCSTR, model: windows::core::PCSTR) -> Result<ID3DBlob> {
    let src = include_str!("shader.hlsl");
    unsafe {
        let (mut code, mut err) = (None, None);
        let r = D3DCompile(src.as_ptr() as _, src.len(), None, None, None, entry, model, 1 << 15, 0, &mut code, Some(&mut err));
        if let (Err(e), Some(m)) = (&r, err) {
            let text = std::slice::from_raw_parts(m.GetBufferPointer() as *const u8, m.GetBufferSize());
            return Err(windows::core::Error::new(e.code(), String::from_utf8_lossy(text)));
        }
        r?;
        Ok(code.unwrap())
    }
}
fn bytes(b: &ID3DBlob) -> &[u8] { unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as _, b.GetBufferSize()) } }

impl Gpu {
    /// Without a window it draws to a texture that `read` returns.
    pub fn new(hwnd: Option<HWND>, w: u32, h: u32) -> Result<Self> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            let mut make = |t| D3D11CreateDevice(None, t, None, D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx));
            make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let (mut swap, mut comp) = (None, None);
            let target: ID3D11Texture2D = if let Some(hwnd) = hwnd {
                let dx: IDXGIDevice = dev.cast()?;
                let f: IDXGIFactory2 = dx.GetAdapter()?.GetParent()?;
                let sc = f.CreateSwapChainForComposition(&dev, &DXGI_SWAP_CHAIN_DESC1 {
                    Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, ..Default::default()
                }, None)?;
                let d: IDCompositionDevice = DCompositionCreateDevice(&dx)?;
                let t = d.CreateTargetForHwnd(hwnd, true)?;
                let v = d.CreateVisual()?;
                v.SetContent(&sc)?;
                t.SetRoot(&v)?;
                d.Commit()?;
                let b = sc.GetBuffer(0)?;
                (swap, comp) = (Some(sc), Some((d, t, v)));
                b
            } else {
                let mut t = None;
                dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() }, None, Some(&mut t))?;
                t.unwrap()
            };
            let mut rtv = None;
            dev.CreateRenderTargetView(&target, None, Some(&mut rtv))?;

            let (vb, pb) = (compile(s!("vs"), s!("vs_5_0"))?, compile(s!("ps"), s!("ps_5_0"))?);
            let (mut vs, mut ps) = (None, None);
            dev.CreateVertexShader(bytes(&vb), None, Some(&mut vs))?;
            dev.CreatePixelShader(bytes(&pb), None, Some(&mut ps))?;
            let stride = size_of::<Quad>() as u32;
            let (mut items, mut consts, mut view, mut blend) = (None, None, None, None);
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: stride * MAX as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32, StructureByteStride: stride }, None, Some(&mut items))?;
            let items: ID3D11Buffer = items.unwrap();
            dev.CreateShaderResourceView(&items, None, Some(&mut view))?;
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut consts))?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: TRUE, SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: 15,
            };
            dev.CreateBlendState(&bd, Some(&mut blend))?;
            let mut rs = None;
            dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: BOOL(1), ..Default::default() }, Some(&mut rs))?;
            ctx.RSSetState(&rs.unwrap());
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&vs.unwrap(), None);
            ctx.PSSetShader(&ps.unwrap(), None);
            ctx.VSSetShaderResources(0, Some(&[view]));
            ctx.VSSetConstantBuffers(0, Some(&[consts.clone()]));
            ctx.PSSetConstantBuffers(0, Some(&[consts.clone()]));
            ctx.OMSetBlendState(&blend.unwrap(), None, u32::MAX);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            Ok(Gpu { ctx, dev, swap, target, rtv: rtv.unwrap(), items, consts: consts.unwrap(), size: (w, h), _comp: comp })
        }
    }

    pub fn draw(&self, quads: &[Quad], time: f32) -> Result<()> {
        let n = quads.len().min(MAX);
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.items, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))?;
            std::ptr::copy_nonoverlapping(quads.as_ptr(), m.pData as *mut Quad, n);
            self.ctx.Unmap(&self.items, 0);
            let c = [self.size.0 as f32, self.size.1 as f32, time, 0.0];
            self.ctx.UpdateSubresource(&self.consts, 0, None, c.as_ptr() as _, 0, 0);
            self.ctx.OMSetRenderTargets(Some(&[Some(self.rtv.clone())]), None);
            self.ctx.ClearRenderTargetView(&self.rtv, &[0.0; 4]);
            self.ctx.DrawInstanced(4, n as u32, 0, 0);
        }
        Ok(())
    }
    /// Shows the frame, then waits for `interval` screen refreshes.
    pub fn present(&self, interval: u32) -> Result<()> {
        match &self.swap { Some(s) => unsafe { s.Present(interval, DXGI_PRESENT(0)).ok() }, None => Ok(()) }
    }
    /// Lets the driver release what it can while nothing is being shown.
    pub fn rest(&self) {
        unsafe {
            self.ctx.Flush();
            if let Ok(d) = self.dev.cast::<IDXGIDevice3>() { d.Trim() }
        }
    }

    #[cfg(feature = "snapshot")]
    pub fn read(&self) -> Result<Vec<u8>> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            self.target.GetDesc(&mut d);
            (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            let mut t = None;
            self.dev.CreateTexture2D(&d, None, Some(&mut t))?;
            let t = t.unwrap();
            self.ctx.CopyResource(&t, &self.target);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut v = vec![];
            for y in 0..self.size.1 { v.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), self.size.0 as usize * 4)) }
            self.ctx.Unmap(&t, 0);
            Ok(v)
        }
    }
}
