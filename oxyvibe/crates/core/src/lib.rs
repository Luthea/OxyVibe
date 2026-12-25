//! OxyVibe core: settings, filters and the live link with the engine.
pub mod dsp;
#[cfg(windows)]
pub mod link;
pub mod presets;
#[cfg(windows)]
pub mod registry;
pub mod settings;
pub mod spectrum;

/// COM class of the engine, in registry form.
pub const ENGINE_CLSID: &str = "{5E0B7C31-9A64-4F1D-8B27-6D3C0A91E4F8}";
pub const ENGINE_CLSID_U128: u128 = 0x5e0b7c31_9a64_4f1d_8b27_6d3c0a91e4f8;
/// Same engine for devices where Windows only runs per-mode effects.
pub const ENGINE_MODE_CLSID: &str = "{5E0B7C32-9A64-4F1D-8B27-6D3C0A91E4F8}";
pub const ENGINE_MODE_CLSID_U128: u128 = 0x5e0b7c32_9a64_4f1d_8b27_6d3c0a91e4f8;
