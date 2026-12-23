// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Public swapchain policies and their resolved presentation snapshot.

use crate::{PresentMode, VMNLError, VMNLErrorKind, VMNLResult};
use vulkano::swapchain::CompositeAlpha;

/// Requested number of swapchain images, distinct from frames in flight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwapchainImageCount {
    /// Start at two and preserve the previous creation minimum across recreation, clamping to
    /// current surface limits. This is the historical policy.
    #[default]
    LegacyAuto,
    /// Require at least this many images. The surface may require a higher minimum.
    Minimum(u32),
    /// Require exactly this many images, including after driver allocation.
    Exact(u32),
}

/// Vulkan surface composition treatment of swapchain image alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositeAlphaMode {
    /// Ignore image alpha and treat every pixel as fully opaque.
    Opaque,
    /// The application supplies color channels already multiplied by alpha.
    PreMultiplied,
    /// The compositor multiplies color channels by alpha.
    PostMultiplied,
    /// Native window-system alpha behavior applies; VMNL does not configure it.
    Inherit,
}

impl CompositeAlphaMode {
    pub(crate) const fn to_vk(self) -> CompositeAlpha {
        match self {
            Self::Opaque => CompositeAlpha::Opaque,
            Self::PreMultiplied => CompositeAlpha::PreMultiplied,
            Self::PostMultiplied => CompositeAlpha::PostMultiplied,
            Self::Inherit => CompositeAlpha::Inherit,
        }
    }

    pub(crate) const fn from_vk(value: CompositeAlpha) -> Option<Self> {
        match value {
            CompositeAlpha::Opaque => Some(Self::Opaque),
            CompositeAlpha::PreMultiplied => Some(Self::PreMultiplied),
            CompositeAlpha::PostMultiplied => Some(Self::PostMultiplied),
            CompositeAlpha::Inherit => Some(Self::Inherit),
            _ => None,
        }
    }
}

/// Requested surface composition mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompositeAlphaPolicy {
    /// Select the first supported mode in the backend's historical flag order.
    #[default]
    LegacyAuto,
    /// Reject a surface that does not support this mode.
    Exact(CompositeAlphaMode),
}

/// CPU-only per-window swapchain configuration.
///
/// The default preserves the historical image-count and alpha policies. Build queries the surface
/// and may allocate swapchain images and dependent attachments. Numeric validation can be performed
/// without a context through [`Self::validate`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwapchainConfig {
    image_count: SwapchainImageCount,
    composite_alpha: CompositeAlphaPolicy,
}

impl SwapchainConfig {
    /// Selects the image-count policy in images, not frames in flight.
    #[must_use]
    pub const fn image_count(mut self, policy: SwapchainImageCount) -> Self {
        self.image_count = policy;
        self
    }

    /// Selects the compositing policy without converting image pixels.
    #[must_use]
    pub const fn composite_alpha(mut self, policy: CompositeAlphaPolicy) -> Self {
        self.composite_alpha = policy;
        self
    }

    /// Returns the requested image-count policy.
    #[must_use]
    pub const fn image_count_value(self) -> SwapchainImageCount {
        self.image_count
    }

    /// Returns the requested composition policy.
    #[must_use]
    pub const fn composite_alpha_value(self) -> CompositeAlphaPolicy {
        self.composite_alpha
    }

    /// Rejects zero image requests before native window creation.
    ///
    /// # Errors
    ///
    /// Returns `InvalidSwapchainImageCount` for a zero minimum or exact count.
    pub fn validate(self) -> VMNLResult<()> {
        if matches!(
            self.image_count,
            SwapchainImageCount::Minimum(0) | SwapchainImageCount::Exact(0)
        ) {
            return Err(VMNLError::new(VMNLErrorKind::InvalidSwapchainImageCount {
                requested: 0,
            }));
        }
        Ok(())
    }

    pub(crate) fn resolve(
        self,
        minimum: u32,
        maximum: Option<u32>,
        supported_alpha: vulkano::swapchain::CompositeAlphas,
        previous_minimum: Option<u32>,
    ) -> VMNLResult<(u32, CompositeAlphaMode)> {
        self.validate()?;
        let maximum_value = maximum.unwrap_or(u32::MAX);
        let requested = match self.image_count {
            SwapchainImageCount::LegacyAuto => previous_minimum.unwrap_or(2),
            SwapchainImageCount::Minimum(count) | SwapchainImageCount::Exact(count) => count,
        };
        if minimum > maximum_value
            || (requested > maximum_value
                && !matches!(self.image_count, SwapchainImageCount::LegacyAuto))
            || matches!(self.image_count, SwapchainImageCount::Exact(count) if count < minimum)
        {
            return Err(VMNLError::new(
                VMNLErrorKind::SwapchainImageCountUnavailable {
                    requested: self.image_count,
                    minimum,
                    maximum,
                },
            ));
        }
        let count = requested.max(minimum).min(maximum_value);
        let alpha = match self.composite_alpha {
            CompositeAlphaPolicy::LegacyAuto => supported_alpha
                .into_iter()
                .next()
                .and_then(CompositeAlphaMode::from_vk),
            CompositeAlphaPolicy::Exact(mode) => supported_alpha
                .into_iter()
                .any(|supported| supported == mode.to_vk())
                .then_some(mode),
        }
        .ok_or_else(|| {
            VMNLError::new(VMNLErrorKind::CompositeAlphaUnavailable {
                requested: self.composite_alpha,
            })
        })?;
        Ok((count, alpha))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulkano::swapchain::CompositeAlphas;

    #[test]
    fn image_count_policies_obey_surface_limits_and_preserve_auto_history() {
        let alpha = CompositeAlphas::OPAQUE;
        let resolve = |policy, minimum, maximum, previous| {
            SwapchainConfig::default()
                .image_count(policy)
                .resolve(minimum, maximum, alpha, previous)
                .map(|result| result.0)
        };
        assert_eq!(
            resolve(SwapchainImageCount::LegacyAuto, 1, Some(3), None).ok(),
            Some(2)
        );
        assert_eq!(
            resolve(SwapchainImageCount::LegacyAuto, 3, Some(4), Some(2)).ok(),
            Some(3)
        );
        assert_eq!(
            resolve(SwapchainImageCount::LegacyAuto, 1, Some(2), Some(3)).ok(),
            Some(2)
        );
        assert_eq!(
            resolve(SwapchainImageCount::Minimum(2), 3, Some(4), None).ok(),
            Some(3)
        );
        assert_eq!(
            resolve(SwapchainImageCount::Minimum(5), 1, Some(4), None)
                .err()
                .map(|error| matches!(
                    error.kind(),
                    VMNLErrorKind::SwapchainImageCountUnavailable { .. }
                )),
            Some(true)
        );
        assert_eq!(
            resolve(SwapchainImageCount::Exact(3), 1, None, None).ok(),
            Some(3)
        );
        assert!(resolve(SwapchainImageCount::Exact(2), 3, Some(4), None).is_err());
        assert!(resolve(SwapchainImageCount::Exact(5), 1, Some(4), None).is_err());
        assert!(resolve(SwapchainImageCount::Exact(0), 1, Some(4), None).is_err());
    }

    #[test]
    fn alpha_policy_rejects_unsupported_and_auto_keeps_flag_order() {
        let supported = CompositeAlphas::OPAQUE | CompositeAlphas::POST_MULTIPLIED;
        let auto = SwapchainConfig::default().resolve(1, None, supported, None);
        assert_eq!(auto.ok(), Some((2, CompositeAlphaMode::Opaque)));
        let exact = SwapchainConfig::default().composite_alpha(CompositeAlphaPolicy::Exact(
            CompositeAlphaMode::PostMultiplied,
        ));
        assert_eq!(
            exact.resolve(1, None, supported, None).ok(),
            Some((2, CompositeAlphaMode::PostMultiplied))
        );
        let unsupported = SwapchainConfig::default()
            .composite_alpha(CompositeAlphaPolicy::Exact(CompositeAlphaMode::Inherit));
        assert!(
            matches!(unsupported.resolve(1, None, supported, None), Err(error) if matches!(error.kind(), VMNLErrorKind::CompositeAlphaUnavailable { .. }))
        );
    }

    #[test]
    fn exact_post_creation_count_cannot_be_silently_reinterpreted() {
        assert!(validate_actual_count(SwapchainImageCount::Minimum(2), 3).is_ok());
        assert!(validate_actual_count(SwapchainImageCount::Exact(3), 3).is_ok());
        assert!(
            matches!(validate_actual_count(SwapchainImageCount::Exact(3), 4), Err(error) if matches!(error.kind(), VMNLErrorKind::SwapchainImageCountMismatch { requested: 3, actual: 4 }))
        );
    }
}

/// Presentation policy requested through the existing window builder methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentModeRequest {
    /// Historical priority order: `Mailbox`, `Immediate`, `FifoRelaxed`, `Fifo`.
    #[default]
    Auto,
    /// The exact mode must be supported.
    Strict(PresentMode),
    /// Use this mode when supported, otherwise apply the automatic order.
    Preferred(PresentMode),
}

/// Snapshot of the latest completely installed swapchain.
///
/// Getters perform no driver queries. A failed or pending recreation leaves this snapshot at the
/// last installed generation; it does not guarantee that rendering is currently possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwapchainInfo {
    pub(crate) requested: SwapchainConfig,
    pub(crate) creation_minimum: u32,
    pub(crate) image_count: u32,
    pub(crate) composite_alpha: CompositeAlphaMode,
    pub(crate) present_request: PresentModeRequest,
    pub(crate) present_mode: PresentMode,
    pub(crate) present_fallback: bool,
}

impl SwapchainInfo {
    /// Returns the original image and alpha policies.
    #[must_use]
    pub const fn requested(self) -> SwapchainConfig {
        self.requested
    }
    /// Returns the minimum passed to Vulkan for this generation.
    #[must_use]
    pub const fn creation_minimum(self) -> u32 {
        self.creation_minimum
    }
    /// Returns the number of images actually created by the driver.
    #[must_use]
    pub const fn image_count(self) -> u32 {
        self.image_count
    }
    /// Returns the selected composition mode.
    #[must_use]
    pub const fn composite_alpha(self) -> CompositeAlphaMode {
        self.composite_alpha
    }
    /// Returns the original presentation request.
    #[must_use]
    pub const fn present_request(self) -> PresentModeRequest {
        self.present_request
    }
    /// Returns the mode selected for this swapchain.
    #[must_use]
    pub const fn present_mode(self) -> PresentMode {
        self.present_mode
    }
    /// Reports whether a preferred presentation mode was unavailable.
    #[must_use]
    pub const fn used_present_fallback(self) -> bool {
        self.present_fallback
    }
}

pub(crate) fn validate_actual_count(policy: SwapchainImageCount, actual: u32) -> VMNLResult<()> {
    if let SwapchainImageCount::Exact(requested) = policy {
        if actual != requested {
            return Err(VMNLError::new(VMNLErrorKind::SwapchainImageCountMismatch {
                requested,
                actual,
            }));
        }
    }
    Ok(())
}
