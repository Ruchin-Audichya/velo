//! Velo extension for gpui-fast-windows 0.1.13 (Apache-2.0).
//! One reusable, device-local copy of the region beneath an opted-in quad.
use anyhow::{Context, Result, ensure};
use gpui::{Background, Quad};
use std::cell::RefCell;
use windows::{
    Win32::Graphics::{Direct3D11::*, Dxgi::Common::DXGI_SAMPLE_DESC},
    core::Interface,
};

thread_local! {
    // Only immutable brush values. No surface or window handles survive here.
    static BRUSHES: RefCell<Vec<Background>> = const { RefCell::new(Vec::new()) };
}

/// Register a distinct fallback brush for use on the UI thread. Evicted
/// brushes and cached draws on another thread retain normal GPUI rendering.
pub fn register(brush: Background) -> Background {
    BRUSHES.with_borrow_mut(|brushes| {
        if !brushes.contains(&brush) {
            if brushes.len() == 16 {
                brushes.remove(0);
            }
            brushes.push(brush);
        }
    });
    brush
}

pub(crate) fn marked(brush: Background) -> bool {
    BRUSHES.with_borrow(|brushes| brushes.contains(&brush))
}

struct Buffer {
    device: ID3D11Device,
    width: u32,
    height: u32,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    clear: ID3D11RenderTargetView,
}

#[derive(Default)]
pub(crate) struct Scratch {
    buffer: Option<Buffer>,
    used: bool,
}

impl Scratch {
    pub(crate) fn finish(&mut self, context: &ID3D11DeviceContext) {
        if !self.used {
            self.buffer = None;
        } else if let Some(b) = &self.buffer {
            // Never carry message pixels into another frame.
            unsafe { context.ClearRenderTargetView(&b.clear, &[0.; 4]) };
        }
        self.used = false;
    }

    pub(crate) fn copy(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        quad: &Quad,
    ) -> Result<ID3D11ShaderResourceView> {
        let mut views = [None];
        // The active target can be a nested clip, so query the current binding.
        unsafe { context.OMGetRenderTargets(Some(&mut views), None) };
        let target = views[0].as_ref().context("missing target")?;
        let source: ID3D11Texture2D = unsafe { target.GetResource()? }.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut desc) };
        ensure!(
            desc.Format == crate::directx_renderer::RENDER_TARGET_FORMAT
                && desc.SampleDesc.Count == 1
                && desc.ArraySize == 1,
            "unsupported backdrop"
        );
        let b = quad.bounds;
        let left = b.origin.x.0.floor() as u32;
        let top = b.origin.y.0.floor() as u32;
        let right = ((b.origin.x.0 + b.size.width.0).ceil() as u32).min(desc.Width);
        let bottom = ((b.origin.y.0 + b.size.height.0).ceil() as u32).min(desc.Height);
        ensure!(right > left && bottom > top, "offscreen");
        let mut width = (right - left).next_multiple_of(64);
        let mut height = (bottom - top).next_multiple_of(64);
        if let Some(old) = &self.buffer
            && old.device == *device
        {
            width = width.max(old.width);
            height = height.max(old.height);
        }
        ensure!(
            u64::from(width) * u64::from(height) * 4 <= 8 * 1024 * 1024,
            "scratch budget"
        );
        if self
            .buffer
            .as_ref()
            .is_none_or(|b| b.width != width || b.height != height || b.device != *device)
        {
            self.buffer = None;
            let info = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: desc.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                ..Default::default()
            };
            let (mut texture, mut view, mut clear) = (None, None, None);
            unsafe { device.CreateTexture2D(&info, None, Some(&mut texture))? };
            let texture = texture.context("scratch texture")?;
            unsafe {
                device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
                device.CreateRenderTargetView(&texture, None, Some(&mut clear))?;
            }
            self.buffer = Some(Buffer {
                device: device.clone(),
                width,
                height,
                texture,
                view: view.context("sample view")?,
                clear: clear.context("clear view")?,
            });
        }
        let buf = self.buffer.as_ref().context("scratch")?;
        let region = D3D11_BOX {
            left,
            top,
            right,
            bottom,
            front: 0,
            back: 1,
        };
        unsafe {
            context.OMSetRenderTargets(None, None);
            context.CopySubresourceRegion(&buf.texture, 0, 0, 0, 0, &source, 0, Some(&region));
            context.OMSetRenderTargets(Some(&views), None);
        }
        self.used = true;
        Ok(buf.view.clone())
    }
}
