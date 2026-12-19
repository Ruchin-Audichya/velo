# Prism composition in Velo

The existing theme resolves tint and contrast once. Keep that contract. During paint,
resolve the source independently of the visual role. The same Crystal button can be
docked over a wallpaper or float over a moving conversation.

| Placement | Required background | Composition |
|---|---|---|
| Window-edge rail and sidebar in Clear | Desktop, if enabled | OS compositor under transparent GPUI chrome |
| Docked header | Theme or wallpaper | Native pane over a matching backing, or a scene sample when the wallpaper lives in GPUI |
| Floating composer and menu | Already painted chat | Ordered GPU copy and refractive pass before foreground |
| Send or mic | Composer under control | New sample after the composer, never the pre-composer copy |
| Message and date rows | Wallpaper tint | Cached theme material, no texture per row |

On macOS, gate the native view by runtime class and selector availability. Use
NSGlassEffectView for eligible underlays and distinguish NSVisualEffectView vibrancy
in diagnostics. Keep the backing, pane host and transparent GPUI Metal layer in that
order. Remove opaque fills along the whole root chain only over approved underlays.
A native underlay cannot sample the GPUI layer above it.

Each window owns its pane set. Use stable semantic IDs, record final bounds, corner
radii, opacity and content mask during paint, and reconcile once per frame including
empty frames. Reconcile retained elements on replay. Convert to AppKit points once
and account for flipped coordinates. Never let the pane own hit testing or focus.
Drop views on close. Reject partial clips that cannot be represented faithfully.

For scene samples, process in scene order, never at window end. Share a snapshot
only when no intervening draw writes its expanded source rectangle. Clip output
to the GPUI mask while preserving the original shape. Invalidate pooled pixels on
resize, device reset, account change, chat change and lock. Never import desktop
pixels. Inactive windows must not request decorative frames.

Windows gpui-fast-windows 0.1.13 uses BGRA8_UNORM in directx_renderer.rs.
draw_surfaces currently succeeds without rendering. Handle the direct and retained
paths explicitly. Never advertise sampled glass based on OS backdrop support.
If no matching source exists, use the accessible opaque material for that pane.
Respect Plain, custom palettes, reduced transparency and high contrast first.

Design reference: [GPUI Liquid Glass](https://github.com/sxhxliang/gpui-liquid-glass/tree/dce9a4dffa353b39ba96266307892cdf249f2c42).
The examples target another GPUI version. No example code or assets are vendored.
