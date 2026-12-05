use livewall_protocol::{AdapterInfo, PerformanceConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    /// Chosen from the detected hardware.
    #[default]
    Auto,
    Low,
    Balanced,
    High,
    Custom,
}

impl PerformanceProfile {
    pub fn preset(self) -> PerformanceConfig {
        let base = PerformanceConfig::default();
        match self {
            Self::Low => PerformanceConfig {
                fps_limit: 30,
                render_scale: 0.5,
                vram_budget_mb: 128,
                ..base
            },
            Self::High => PerformanceConfig {
                fps_limit: 0,
                render_scale: 1.0,
                vram_budget_mb: 512,
                ..base
            },
            Self::Balanced | Self::Auto | Self::Custom => PerformanceConfig {
                fps_limit: 60,
                render_scale: 0.75,
                vram_budget_mb: 256,
                ..base
            },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub adapter: Option<AdapterInfo>,
    pub has_battery: bool,
    pub cpu_threads: usize,
}

/// Picks a profile from the GPU class and power source.
pub fn detect_profile(hardware: &HardwareInfo) -> PerformanceProfile {
    let Some(adapter) = &hardware.adapter else {
        return PerformanceProfile::Balanced;
    };
    if adapter.software || hardware.cpu_threads.max(1) <= 2 {
        return PerformanceProfile::Low;
    }
    let vram = adapter.dedicated_video_memory_mb;
    match (vram, hardware.has_battery) {
        // Discrete GPU with plenty of memory.
        (v, false) if v >= 4096 => PerformanceProfile::High,
        (v, true) if v >= 6144 => PerformanceProfile::High,
        // Integrated graphics report little or no dedicated memory.
        (v, _) if v < 512 => {
            if hardware.has_battery {
                PerformanceProfile::Low
            } else {
                PerformanceProfile::Balanced
            }
        }
        _ => PerformanceProfile::Balanced,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(vram: u64, battery: bool) -> HardwareInfo {
        HardwareInfo {
            adapter: Some(AdapterInfo {
                dedicated_video_memory_mb: vram,
                ..Default::default()
            }),
            has_battery: battery,
            cpu_threads: 8,
        }
    }

    #[test]
    fn detection() {
        assert_eq!(detect_profile(&hw(8192, false)), PerformanceProfile::High);
        assert_eq!(
            detect_profile(&hw(4096, true)),
            PerformanceProfile::Balanced
        );
        assert_eq!(detect_profile(&hw(128, true)), PerformanceProfile::Low);
        assert_eq!(
            detect_profile(&hw(128, false)),
            PerformanceProfile::Balanced
        );
        assert_eq!(
            detect_profile(&HardwareInfo::default()),
            PerformanceProfile::Balanced
        );
    }

    #[test]
    fn resolve_uses_custom_and_gpu_preference() {
        let mut settings = super::super::PerformanceSettings {
            profile: PerformanceProfile::Custom,
            ..Default::default()
        };
        settings.custom.fps_limit = 1000;
        settings.gpu_preference = livewall_protocol::GpuPreference::PowerSaving;
        let (profile, config) = settings.resolve(&hw(8192, false));
        assert_eq!(profile, PerformanceProfile::Custom);
        assert_eq!(config.fps_limit, 360);
        assert_eq!(
            config.gpu_preference,
            livewall_protocol::GpuPreference::PowerSaving
        );
    }
}
