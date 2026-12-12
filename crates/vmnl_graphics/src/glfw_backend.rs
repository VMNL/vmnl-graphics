// SPDX-FileCopyrightText: 2026 Hugo Duda
// SPDX-License-Identifier: MIT

//! Private boundary for GLFW diagnostics and platform-sensitive operations.

use crate::window::CursorImage;
use crate::{
    GamepadAxis, GamepadButton, GamepadState, JoystickId, JoystickSample, StandardCursor,
    VMNLError, VMNLErrorKind, VMNLResult,
};
use std::{ffi::CStr, ptr::NonNull, slice};

pub(crate) struct NativeCursor(NonNull<glfw::ffi::GLFWcursor>);

/// Keeps libdecor's Wayland message metadata mapped until GLFW disconnects the display.
#[cfg(target_os = "linux")]
pub(crate) struct LibdecorGuard(NonNull<libc::c_void>);

#[cfg(target_os = "linux")]
impl LibdecorGuard {
    /// Retains only the optional module already selected and loaded by GLFW.
    pub(crate) fn retain(glfw: &glfw::Glfw) -> Option<Self> {
        if glfw.get_platform() != glfw::Platform::Wayland {
            return None;
        }

        // GLFW 3.4 unloads libdecor before wl_display_disconnect releases queued closures.
        // Their wl_message pointers can still refer to libdecor's static metadata (#2744).
        // SAFETY: The static name is NUL-terminated. RTLD_NOLOAD prevents loading a new module
        // or running constructors; a successful call acquires one owned loader reference.
        let handle = unsafe {
            libc::dlopen(
                c"libdecor-0.so.0".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_NOLOAD,
            )
        };
        NonNull::new(handle).map(Self)
    }
}

#[cfg(target_os = "linux")]
impl Drop for LibdecorGuard {
    fn drop(&mut self) {
        // SAFETY: This is the successful dlopen reference owned exclusively by this guard.
        // GlfwRuntime declares this guard after its GLFW token, so its display is disconnected
        // before the reference is released. No function or data pointer escapes this guard.
        unsafe { libc::dlclose(self.0.as_ptr()) };
    }
}

/// Initializes GLFW and installs the runtime's native error callback.
pub(crate) fn init(
    callback: impl FnMut(glfw::Error, String) + 'static,
) -> Result<glfw::Glfw, glfw::InitError> {
    glfw::init(callback)
}

/// Replaces the callback on the active GLFW runtime.
pub(crate) fn set_error_callback(
    glfw: &mut glfw::Glfw,
    callback: impl FnMut(glfw::Error, String) + 'static,
) {
    glfw.set_error_callback(callback);
}

/// Maps native GLFW errors to their VMNL error categories.
pub(crate) fn map_error(error: glfw::Error) -> VMNLErrorKind {
    match error {
        glfw::Error::ApiUnavailable
        | glfw::Error::CursorUnavailable
        | glfw::Error::FeatureUnavailable
        | glfw::Error::FeatureUnimplemented
        | glfw::Error::PlatformUnavailable => VMNLErrorKind::GlfwUnsupportedPlatform,
        glfw::Error::VersionUnavailable => VMNLErrorKind::GlfwVersionMismatch,
        glfw::Error::PlatformError => VMNLErrorKind::GlfwPlatformError,
        glfw::Error::NotInitialized => VMNLErrorKind::GlfwInitFailed,
        glfw::Error::NoCurrentContext | glfw::Error::NoWindowContext => {
            VMNLErrorKind::GlfwContextCreationFailed
        }
        // Invalid values, allocation/format failures, unexpected NoError, unknown raw codes and
        // future non-exhaustive variants all retain the conservative unknown category.
        _ => VMNLErrorKind::GlfwUnknownError,
    }
}

/// Formats the native callback's error and description for VMNL diagnostics.
pub(crate) fn callback_message(error: glfw::Error, description: String) -> String {
    match error {
        glfw::Error::Unknown(code) => format!("GLFW unknown error {code}: {description}"),
        _ => description,
    }
}

/// Copies one GLFW sample while its returned pointers are valid.
pub(crate) fn sample_joystick(id: JoystickId) -> Result<Option<JoystickSample>, String> {
    #[cfg(test)]
    joystick_calls::record(|calls| calls.samples.push(id));

    // SAFETY: `JoystickId` restricts `id` to GLFW's documented 0..=15 range. The shared runtime
    // is initialized, and callers obey GLFW's main-platform-thread requirement. Every returned
    // array or string is copied before another operation can invalidate its pointer.
    unsafe {
        if glfw::ffi::glfwJoystickPresent(id.as_raw()) != glfw::ffi::GLFW_TRUE {
            return Ok(None);
        }

        let mut axis_count = 0;
        let axis_ptr = glfw::ffi::glfwGetJoystickAxes(id.as_raw(), &raw mut axis_count);
        let axes = copy_glfw_array(axis_ptr, axis_count, "axes")?;

        let mut button_count = 0;
        let button_ptr = glfw::ffi::glfwGetJoystickButtons(id.as_raw(), &raw mut button_count);
        let buttons = copy_glfw_array(button_ptr, button_count, "buttons")?;

        let mut hat_count = 0;
        let hat_ptr = glfw::ffi::glfwGetJoystickHats(id.as_raw(), &raw mut hat_count);
        let hats = copy_glfw_array(hat_ptr, hat_count, "hats")?;

        let name = copy_glfw_string(glfw::ffi::glfwGetJoystickName(id.as_raw()));
        let guid = copy_glfw_string(glfw::ffi::glfwGetJoystickGUID(id.as_raw()));

        let gamepad = if glfw::ffi::glfwJoystickIsGamepad(id.as_raw()) == glfw::ffi::GLFW_TRUE {
            let name = copy_glfw_string(glfw::ffi::glfwGetGamepadName(id.as_raw()));
            let mut state = glfw::ffi::GLFWgamepadstate {
                buttons: [0; GamepadButton::COUNT],
                axes: [0.0; GamepadAxis::COUNT],
            };
            if glfw::ffi::glfwGetGamepadState(id.as_raw(), &raw mut state) == glfw::ffi::GLFW_TRUE {
                Some(GamepadState::from_native(name, state.buttons, state.axes))
            } else {
                None
            }
        } else {
            None
        };

        Ok(Some(JoystickSample::from_native(
            id, name, guid, axes, buttons, hats, gamepad,
        )))
    }
}

/// Registers the process-wide native joystick callback.
///
/// The caller owns the active GLFW runtime and manages the callback's registration lifetime.
pub(crate) fn set_joystick_callback(
    glfw: &mut glfw::Glfw,
    callback: impl FnMut(glfw::JoystickId, glfw::JoystickEvent) + 'static,
) {
    #[cfg(test)]
    joystick_calls::record(|calls| calls.callback_installs += 1);
    glfw.set_joystick_callback(callback);
}

/// Stops native joystick event delivery to the installed callback.
pub(crate) fn unset_joystick_callback(glfw: &mut glfw::Glfw) {
    #[cfg(test)]
    joystick_calls::record(|calls| calls.callback_removals += 1);
    glfw.unset_joystick_callback();
}

// Observe VMNL's backend calls, not GLFW's internal device enumeration. Thread-local storage
// keeps parallel pure tests isolated; only the runtime-owning thread makes these calls.
#[cfg(test)]
pub(crate) mod joystick_calls {
    use super::JoystickId;
    use std::cell::RefCell;

    #[derive(Debug, Default, PartialEq, Eq)]
    pub(crate) struct Calls {
        pub(crate) samples: Vec<JoystickId>,
        pub(crate) callback_installs: usize,
        pub(crate) callback_removals: usize,
    }

    thread_local! {
        static CALLS: RefCell<Calls> = RefCell::new(Calls::default());
    }

    pub(super) fn record(operation: impl FnOnce(&mut Calls)) {
        CALLS.with_borrow_mut(operation);
    }

    pub(crate) fn take() -> Calls {
        CALLS.with_borrow_mut(std::mem::take)
    }
}

/// Submits a NUL-terminated mapping database to the active GLFW runtime.
///
/// The caller checks native diagnostics when GLFW rejects the update.
pub(crate) fn update_gamepad_mappings(mappings: &std::ffi::CStr) -> bool {
    // SAFETY: `CStr` guarantees a non-null, NUL-terminated string whose allocation outlives this
    // call. The shared runtime and main-thread precondition are enforced by `InputRuntime`.
    unsafe { glfw::ffi::glfwUpdateGamepadMappings(mappings.as_ptr()) == glfw::ffi::GLFW_TRUE }
}

/// Reads the opaque pointer associated with a native joystick slot.
///
/// The caller retains responsibility for the pointee's lifetime and valid access.
pub(crate) fn get_joystick_user_pointer(id: JoystickId) -> *mut std::ffi::c_void {
    // SAFETY: `JoystickId` restricts the slot to GLFW's 0..=15 range. The owning InputRuntime
    // keeps GLFW initialized and confines this call to GLFW's platform thread.
    unsafe { glfw::ffi::glfwGetJoystickUserPointer(id.as_raw()) }
}

/// Associates an opaque pointer with a native joystick slot.
///
/// The caller owns the allocation and its lifetime. GLFW stores the pointer.
pub(crate) fn set_joystick_user_pointer(id: JoystickId, pointer: *mut std::ffi::c_void) {
    // SAFETY: `JoystickId` restricts the slot to GLFW's 0..=15 range. The owning InputRuntime
    // keeps GLFW initialized; GLFW stores the opaque pointer without dereferencing it.
    unsafe { glfw::ffi::glfwSetJoystickUserPointer(id.as_raw(), pointer) };
}

/// # Safety
/// `pointer` and `count` must be the matching pointer/count pair just returned by GLFW for a live
/// joystick on its main platform thread. No GLFW call may invalidate the array before the copy.
unsafe fn copy_glfw_array<T: Copy>(
    pointer: *const T,
    count: std::ffi::c_int,
    label: &str,
) -> Result<Vec<T>, String> {
    let count = usize::try_from(count)
        .map_err(|_| format!("GLFW returned a negative joystick {label} count"))?;
    if pointer.is_null() {
        return if count == 0 {
            Ok(Vec::new())
        } else {
            Err(format!(
                "GLFW returned a null joystick {label} pointer with count {count}"
            ))
        };
    }
    if count == 0 {
        return Ok(Vec::new());
    }

    // SAFETY: The pointer and count come from the matching GLFW 3.4 query. GLFW documents the
    // array as valid until its invalidation boundary; this helper copies it immediately, and the
    // non-null/count checks establish the slice's length preconditions.
    Ok(unsafe { slice::from_raw_parts(pointer, count) }.to_vec())
}

fn copy_glfw_string(pointer: *const std::ffi::c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }

    // SAFETY: GLFW returns null-terminated UTF-8 device strings for the duration of the current
    // connection/runtime. `to_string_lossy` makes the owned copy without retaining that pointer.
    Some(
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// Reports the backend of the initialized GLFW runtime.
pub(crate) fn backend_name(glfw: &glfw::Glfw) -> &'static str {
    match glfw.get_platform() {
        glfw::Platform::Any => "any",
        glfw::Platform::Null => "null",
        glfw::Platform::Wayland => "wayland",
        glfw::Platform::X11 => "x11",
        glfw::Platform::Win32 => "win32",
        glfw::Platform::MacOS => "cocoa",
    }
}

/// Applies an already validated aspect ratio to a live GLFW window.
///
/// Use two positive terms to set a ratio or the no-preference sentinel for both terms to clear it.
pub(crate) fn set_aspect_ratio(
    window: &mut glfw::PWindow,
    numerator: std::ffi::c_int,
    denominator: std::ffi::c_int,
) {
    use glfw::Context as _;

    // SAFETY: `window` owns a live GLFW window for the duration of this exclusive borrow. VMNL
    // validates both terms before this call, or supplies GLFW_DONT_CARE for both terms.
    unsafe {
        glfw::ffi::glfwSetWindowAspectRatio(window.window_ptr(), numerator, denominator);
    }
}

/// Creates a native cursor through the active GLFW runtime.
///
/// The caller retains the runtime until the cursor is destroyed.
///
/// # Errors
///
/// Translates the GLFW error when the native cursor handle is null.
pub(crate) fn create_standard_cursor(shape: StandardCursor) -> VMNLResult<NativeCursor> {
    clear_error();
    let native_shape = standard_cursor_shape(shape);

    // SAFETY: GLFW is kept initialized by the calling `Context`; `native_shape` is one of the ten
    // GLFW 3.4 standard cursor constants, and the call runs on the context's platform thread.
    let cursor = unsafe { glfw::ffi::glfwCreateStandardCursor(native_shape) };
    NonNull::new(cursor)
        .map(NativeCursor)
        .ok_or_else(last_error)
}

const fn standard_cursor_shape(shape: StandardCursor) -> std::os::raw::c_int {
    match shape {
        StandardCursor::Arrow => glfw::ffi::GLFW_ARROW_CURSOR,
        StandardCursor::IBeam => glfw::ffi::GLFW_IBEAM_CURSOR,
        StandardCursor::Crosshair => glfw::ffi::GLFW_CROSSHAIR_CURSOR,
        StandardCursor::PointingHand => glfw::ffi::GLFW_POINTING_HAND_CURSOR,
        StandardCursor::ResizeEastWest => glfw::ffi::GLFW_RESIZE_EW_CURSOR,
        StandardCursor::ResizeNorthSouth => glfw::ffi::GLFW_RESIZE_NS_CURSOR,
        StandardCursor::ResizeNorthwestSoutheast => glfw::ffi::GLFW_RESIZE_NWSE_CURSOR,
        StandardCursor::ResizeNortheastSouthwest => glfw::ffi::GLFW_RESIZE_NESW_CURSOR,
        StandardCursor::ResizeAll => glfw::ffi::GLFW_RESIZE_ALL_CURSOR,
        StandardCursor::NotAllowed => glfw::ffi::GLFW_NOT_ALLOWED_CURSOR,
    }
}

/// Creates a native cursor from a validated RGBA8 image.
///
/// The supplied pixels cover the declared dimensions and the hotspot lies within the image. GLFW
/// copies the pixels during the call.
///
/// # Errors
///
/// Translates the GLFW error when the native cursor handle is null.
pub(crate) fn create_cursor(image: CursorImage, pixels: &[u8]) -> VMNLResult<NativeCursor> {
    clear_error();
    let native_image = glfw::ffi::GLFWimage {
        width: image.width,
        height: image.height,
        pixels: pixels.as_ptr().cast_mut(),
    };

    // SAFETY: `CursorImage` is constructed after validation or from VMNL's fixed one-pixel
    // transparent image. Both paths provide positive dimensions, an exact RGBA8 byte length and
    // an in-bounds hotspot. GLFW copies `pixels` before returning.
    let cursor = unsafe {
        glfw::ffi::glfwCreateCursor(&raw const native_image, image.hotspot_x, image.hotspot_y)
    };
    NonNull::new(cursor)
        .map(NativeCursor)
        .ok_or_else(last_error)
}

/// Associates a native cursor with the window or requests the GLFW default.
///
/// Keep a supplied cursor alive until the window replaces the association or is destroyed.
pub(crate) fn set_cursor(
    window: &mut glfw::PWindow,
    cursor: Option<&NativeCursor>,
) -> VMNLResult<()> {
    use glfw::Context as _;

    clear_error();
    // SAFETY: `window` owns a live GLFW window for this exclusive borrow. A supplied cursor is a
    // live native handle retained by the caller until this operation succeeds and the window
    // stores its own shared owner.
    unsafe {
        glfw::ffi::glfwSetCursor(
            window.window_ptr(),
            cursor.map_or(std::ptr::null_mut(), |cursor| cursor.0.as_ptr()),
        );
    }
    operation_result()
}

/// Applies the effective GLFW cursor mode to a live window.
///
/// The caller resolves VMNL's desired policy to the native mode before this call.
pub(crate) fn set_cursor_mode(
    window: &mut glfw::PWindow,
    mode: glfw::CursorMode,
) -> VMNLResult<()> {
    use glfw::Context as _;

    clear_error();
    // SAFETY: `window` owns a live GLFW window for this exclusive borrow, `mode` is a valid GLFW
    // cursor-mode constant, and VMNL's window API is confined to the GLFW platform thread.
    unsafe {
        glfw::ffi::glfwSetInputMode(
            window.window_ptr(),
            glfw::ffi::GLFW_CURSOR,
            mode as std::os::raw::c_int,
        );
    }
    operation_result()
}

/// Destroys the native handle exactly once while its GLFW runtime is still alive.
pub(crate) fn destroy_cursor(cursor: &NativeCursor) {
    // SAFETY: `NativeCursor` is created only from a non-null GLFW cursor handle and destroyed once
    // by its owning `CursorResource`. That resource retains a GLFW token through this call.
    unsafe {
        glfw::ffi::glfwDestroyCursor(cursor.0.as_ptr());
    }
}

fn clear_error() {
    let _ = glfw::get_error();
}

fn operation_result() -> VMNLResult<()> {
    let (error, _) = glfw::get_error_string();
    if error == glfw::Error::NoError {
        Ok(())
    } else {
        Err(VMNLError::new(map_error(error)))
    }
}

fn last_error() -> VMNLError {
    let (error, _) = glfw::get_error_string();
    VMNLError::new(map_error(error))
}

#[cfg(test)]
mod tests {
    use super::{callback_message, map_error, standard_cursor_shape};
    use crate::{StandardCursor, VMNLErrorKind};

    #[test]
    fn maps_every_standard_cursor_to_its_glfw_3_4_shape() {
        let cases = [
            (StandardCursor::Arrow, glfw::ffi::GLFW_ARROW_CURSOR),
            (StandardCursor::IBeam, glfw::ffi::GLFW_IBEAM_CURSOR),
            (StandardCursor::Crosshair, glfw::ffi::GLFW_CROSSHAIR_CURSOR),
            (
                StandardCursor::PointingHand,
                glfw::ffi::GLFW_POINTING_HAND_CURSOR,
            ),
            (
                StandardCursor::ResizeEastWest,
                glfw::ffi::GLFW_RESIZE_EW_CURSOR,
            ),
            (
                StandardCursor::ResizeNorthSouth,
                glfw::ffi::GLFW_RESIZE_NS_CURSOR,
            ),
            (
                StandardCursor::ResizeNorthwestSoutheast,
                glfw::ffi::GLFW_RESIZE_NWSE_CURSOR,
            ),
            (
                StandardCursor::ResizeNortheastSouthwest,
                glfw::ffi::GLFW_RESIZE_NESW_CURSOR,
            ),
            (StandardCursor::ResizeAll, glfw::ffi::GLFW_RESIZE_ALL_CURSOR),
            (
                StandardCursor::NotAllowed,
                glfw::ffi::GLFW_NOT_ALLOWED_CURSOR,
            ),
        ];

        for (shape, expected) in cases {
            assert_eq!(standard_cursor_shape(shape), expected);
        }
    }

    #[test]
    fn maps_glfw_errors_to_vmnl_categories() {
        let cases = [
            (
                glfw::Error::ApiUnavailable,
                VMNLErrorKind::GlfwUnsupportedPlatform,
            ),
            (
                glfw::Error::CursorUnavailable,
                VMNLErrorKind::GlfwUnsupportedPlatform,
            ),
            (
                glfw::Error::FeatureUnavailable,
                VMNLErrorKind::GlfwUnsupportedPlatform,
            ),
            (
                glfw::Error::FeatureUnimplemented,
                VMNLErrorKind::GlfwUnsupportedPlatform,
            ),
            (
                glfw::Error::PlatformUnavailable,
                VMNLErrorKind::GlfwUnsupportedPlatform,
            ),
            (
                glfw::Error::VersionUnavailable,
                VMNLErrorKind::GlfwVersionMismatch,
            ),
            (glfw::Error::PlatformError, VMNLErrorKind::GlfwPlatformError),
            (glfw::Error::NotInitialized, VMNLErrorKind::GlfwInitFailed),
            (
                glfw::Error::NoWindowContext,
                VMNLErrorKind::GlfwContextCreationFailed,
            ),
            (
                glfw::Error::NoCurrentContext,
                VMNLErrorKind::GlfwContextCreationFailed,
            ),
            (glfw::Error::NoError, VMNLErrorKind::GlfwUnknownError),
            (glfw::Error::InvalidEnum, VMNLErrorKind::GlfwUnknownError),
            (glfw::Error::InvalidValue, VMNLErrorKind::GlfwUnknownError),
            (glfw::Error::OutOfMemory, VMNLErrorKind::GlfwUnknownError),
            (
                glfw::Error::FormatUnavailable,
                VMNLErrorKind::GlfwUnknownError,
            ),
            (glfw::Error::Unknown(-42), VMNLErrorKind::GlfwUnknownError),
        ];

        for (source, expected) in cases {
            assert_eq!(
                std::mem::discriminant(&map_error(source)),
                std::mem::discriminant(&expected)
            );
        }
    }

    #[test]
    fn unknown_error_message_preserves_raw_code() {
        assert_eq!(
            callback_message(glfw::Error::Unknown(-42), "details".to_owned()),
            "GLFW unknown error -42: details"
        );
    }
}
