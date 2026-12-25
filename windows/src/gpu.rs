//! Direct3D 11 compute host for shaders/cat.hlsl. One dispatch solves the
//! rig, a second one draws the pixels, and both are read back.
use crate::geom::*;
use crate::pose::*;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Error, Interface, Result};

const RIG_STRIDE: u32 = 420;
const JOINTS: usize = 30;
/// Rows of the shader's constant buffer.
const PARAMS: usize = 128;

pub struct Frame {
    /// Premultiplied RGBA, `side` pixels square.
    pub rgba: Vec<u8>,
    pub side: usize,
    /// x and y in the 256-unit sprite space (y down), then height and depth.
    pub joints: [V4; JOINTS],
}

struct Canvas { side: u32, texture: ID3D11Texture2D, view: ID3D11UnorderedAccessView, staging: ID3D11Texture2D }

pub struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pose: ID3D11ComputeShader,
    kitten: ID3D11ComputeShader,
    params: ID3D11Buffer,
    rig_uav: ID3D11UnorderedAccessView,
    rig_srv: ID3D11ShaderResourceView,
    joints: ID3D11Buffer,
    joints_uav: ID3D11UnorderedAccessView,
    joints_staging: ID3D11Buffer,
    canvas: Option<Canvas>,
}

/// Fills the out parameters that the COM methods use instead of returning.
fn made<T>(f: impl FnOnce(*mut Option<T>) -> Result<()>) -> Result<T> {
    let mut out = None;
    f(&mut out)?;
    out.ok_or_else(Error::empty)
}

fn layer(s: &PoseSample) -> [V4; 9] {
    [
        v4(s.pose.rig_id(), s.pose.progress(s.time) as f32, s.yaw as f32, s.weight as f32),
        s.motion, s.look, s.action, v4(s.edge, s.spin as f32, 0.0, 0.0),
        s.scroll, s.expression.face, s.expression.body, s.expression.detail,
    ]
}

fn parameters(m: &Moment, side: u32, samples: u32) -> [V4; PARAMS] {
    let mut p = [V4::ZERO; PARAMS];
    let now = layer(&PoseSample::new(m));
    // A display crossing names a previous pose without recording layers.
    let bare;
    let layers = match (m.source.is_empty(), m.previous) {
        (true, Some(pose)) if m.blend < 1.0 => {
            let mut old = Moment::new(pose, m.previous_time, m.yaw);
            old.stride_scale = m.stride_scale;
            old.lift = m.lift;
            old.bank = m.bank;
            old.spin_sign = m.spin_sign;
            old.turn_phase = m.turn_phase;
            bare = [PoseSample::new(&old)];
            &bare[..]
        }
        _ => &m.source[..],
    };
    let layers = &layers[..layers.len().min((PARAMS - 10) / 9)];
    p[0] = v4(now[0][0], now[0][1], now[0][2], samples as f32);
    p[1] = now[1];
    p[2] = v4(-1.0, 0.0, if layers.is_empty() { 1.0 } else { m.blend as f32 }, m.spin_sign as f32);
    p[3] = now[2];
    p[4] = now[3];
    p[5] = v4(m.edge_leap, layers.len() as f32, side as f32, 0.0);
    p[6..10].copy_from_slice(&now[5..9]);
    for (i, s) in layers.iter().enumerate() { p[10 + 9 * i..19 + 9 * i].copy_from_slice(&layer(s)) }
    p
}

impl Gpu {
    pub fn new() -> Result<Gpu> {
        // A machine without a usable GPU driver still gets the software one.
        Self::with_driver(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| Self::with_driver(D3D_DRIVER_TYPE_WARP))
    }

    pub fn with_driver(driver: D3D_DRIVER_TYPE) -> Result<Gpu> {
        unsafe {
            let mut context = None;
            let device: ID3D11Device = made(|out| {
                D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_SINGLETHREADED,
                                  Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(out), None, Some(&mut context))
            })?;
            let buffer = |bytes: u32, usage, bind: i32, misc: i32, stride: u32, cpu: u32| {
                let d = D3D11_BUFFER_DESC { ByteWidth: bytes, Usage: usage, BindFlags: bind as u32, CPUAccessFlags: cpu,
                                            MiscFlags: misc as u32, StructureByteStride: stride };
                made(|out| device.CreateBuffer(&d, None, Some(out)))
            };
            let structured = D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0;
            let shared = D3D11_BIND_UNORDERED_ACCESS.0 | D3D11_BIND_SHADER_RESOURCE.0;
            let marks = (JOINTS * 16) as u32;
            let rig = buffer(RIG_STRIDE, D3D11_USAGE_DEFAULT, shared, structured, RIG_STRIDE, 0)?;
            let joints = buffer(marks, D3D11_USAGE_DEFAULT, shared, structured, 16, 0)?;
            Ok(Gpu {
                pose: made(|o| device.CreateComputeShader(include_bytes!(concat!(env!("OUT_DIR"), "/pose.cso")), None, Some(o)))?,
                kitten: made(|o| device.CreateComputeShader(include_bytes!(concat!(env!("OUT_DIR"), "/kitten.cso")), None, Some(o)))?,
                params: buffer((PARAMS * 16) as u32, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER.0, 0, 0, 0)?,
                rig_uav: made(|o| device.CreateUnorderedAccessView(&rig, None, Some(o)))?,
                rig_srv: made(|o| device.CreateShaderResourceView(&rig, None, Some(o)))?,
                joints_uav: made(|o| device.CreateUnorderedAccessView(&joints, None, Some(o)))?,
                joints_staging: buffer(marks, D3D11_USAGE_STAGING, 0, 0, 0, D3D11_CPU_ACCESS_READ.0 as u32)?,
                joints,
                context: context.ok_or_else(Error::empty)?,
                device,
                canvas: None,
            })
        }
    }

    fn canvas(&mut self, side: u32) -> Result<&Canvas> {
        if self.canvas.as_ref().is_none_or(|c| c.side != side) {
            let mut d = D3D11_TEXTURE2D_DESC {
                Width: side, Height: side, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32, CPUAccessFlags: 0, MiscFlags: 0,
            };
            unsafe {
                let texture = made(|o| self.device.CreateTexture2D(&d, None, Some(o)))?;
                let view = made(|o| self.device.CreateUnorderedAccessView(&texture, None, Some(o)))?;
                (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
                let staging = made(|o| self.device.CreateTexture2D(&d, None, Some(o)))?;
                self.canvas = Some(Canvas { side, texture, view, staging });
            }
        }
        self.canvas.as_ref().ok_or_else(Error::empty)
    }

    /// An error usually means that the device was removed. Make a new `Gpu`.
    pub fn render(&mut self, m: &Moment, side: u32, samples: u32) -> Result<Frame> {
        let side = side.clamp(16, 1024);
        let params = parameters(m, side, samples);
        self.canvas(side)?;
        let c = self.canvas.as_ref().ok_or_else(Error::empty)?;
        let g = &self.context;
        unsafe {
            g.UpdateSubresource(&self.params, 0, None, params.as_ptr().cast(), 0, 0);
            g.CSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            let bind = |views: [Option<ID3D11UnorderedAccessView>; 2]| g.CSSetUnorderedAccessViews(0, 2, Some(views.as_ptr()), None);
            bind([Some(self.rig_uav.clone()), Some(self.joints_uav.clone())]);
            g.CSSetShader(&self.pose, None);
            g.Dispatch(1, 1, 1);
            bind([Some(c.view.clone()), None]);
            g.CSSetShaderResources(0, Some(&[Some(self.rig_srv.clone())]));
            g.CSSetShader(&self.kitten, None);
            g.Dispatch(side.div_ceil(8), side.div_ceil(8), 1);
            bind([None, None]);
            g.CSSetShaderResources(0, Some(&[None]));
            g.CopyResource(&c.staging, &c.texture);
            g.CopyResource(&self.joints_staging, &self.joints);

            let (row, n) = (side as usize * 4, side as usize);
            let mut rgba = vec![0u8; row * n];
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            g.Map(&c.staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for y in 0..n {
                let from = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                std::ptr::copy_nonoverlapping(from, rgba.as_mut_ptr().add(y * row), row);
            }
            g.Unmap(&c.staging, 0);
            let mut joints = [V4::ZERO; JOINTS];
            g.Map(&self.joints_staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for (i, j) in joints.iter_mut().enumerate() { *j = V(map.pData.cast::<[f32; 4]>().add(i).read_unaligned()) }
            g.Unmap(&self.joints_staging, 0);
            Ok(Frame { rgba, side: n, joints })
        }
    }

    pub fn name(&self) -> Option<String> {
        use windows::Win32::Graphics::Dxgi::IDXGIDevice;
        let d = unsafe { self.device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.GetDesc().ok()? };
        Some(String::from_utf16_lossy(&d.Description).trim_end_matches('\0').into())
    }
}
