//! JNI implementations of the Android platform hooks against framework (`android.*` / `java.*`)
//! APIs, for the NativeActivity APK with `android:hasCode="false"` (no dex, no Java activity class).
//!
//! The pure encoding/validation rules live here too so host tests can cover them without JNI:
//! the versioned AES-GCM sealed-secret envelope (and the legacy Java format still readable),
//! HTTPS link validation, asset path validation, DNS address parsing and the `/proc/self/maps`
//! fallback for the library folder.
//!
//! Every JNI entry point here is called through [`crate::android::with_activity`], which owns the
//! `AttachGuard` and a `with_local_frame`, and clears any pending Java exception after the call.
//! The functions below also clear exceptions before returning errors so a failed hook never
//! leaves the calling thread's JVM in an exceptional state. A thread already attached to the JVM
//! keeps its local references only until that local frame pops.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

/// Magic prefix of the versioned sealed-secret blob: `SLSB` followed by a version byte.
const SEAL_MAGIC: [u8; 4] = *b"SLSB";
/// Current sealed-secret format version.
pub(crate) const SEAL_VERSION: u8 = 1;
/// AES-GCM nonces are 12 bytes in this format; decoding tolerates the legacy 12..=16 range.
const MIN_NONCE_LEN: usize = 12;
const MAX_NONCE_LEN: usize = 16;
/// AES-GCM tag is 128 bits (16 bytes) and is appended to the ciphertext.
const SEAL_TAG_LEN: usize = 16;
/// Upper bound for a sealed secret, to reject corrupt or hostile blobs before allocating.
pub(crate) const MAX_SEALED_LEN: usize = 1024 * 1024;

/// Why a sealed-secret blob or the values handed to the packer are invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SealError {
    TooShort,
    TooLarge(usize),
    UnsupportedVersion(u8),
    BadNonceLength(usize),
    TagTooShort(usize),
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "sealed secret is too short"),
            Self::TooLarge(len) => write!(f, "sealed secret is too large ({len} bytes)"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported sealed secret version {version}")
            }
            Self::BadNonceLength(len) => write!(f, "invalid AES-GCM nonce length {len}"),
            Self::TagTooShort(len) => {
                write!(f, "AES-GCM tag or ciphertext too short ({len} bytes)")
            }
        }
    }
}

/// The fields of a sealed secret, borrowed from its envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SealedBlob<'a> {
    /// [`SEAL_VERSION`] for the versioned format, or 0 for the legacy Java envelope
    /// `[nonce_len][nonce][ciphertext+tag]` legacy envelope format.
    pub(crate) version: u8,
    pub(crate) nonce: &'a [u8],
    /// AES-GCM ciphertext followed by its 16-byte authentication tag.
    pub(crate) ciphertext: &'a [u8],
}

fn valid_nonce_len(len: usize) -> bool {
    (MIN_NONCE_LEN..=MAX_NONCE_LEN).contains(&len)
}

/// Pack a nonce and ciphertext-with-tag into the versioned envelope:
/// `"SLSB" | version(1) | nonce_len(1) | nonce | ciphertext | tag(16)`.
pub(crate) fn encode_sealed(
    nonce: &[u8],
    ciphertext_with_tag: &[u8],
) -> Result<Vec<u8>, SealError> {
    if !valid_nonce_len(nonce.len()) {
        return Err(SealError::BadNonceLength(nonce.len()));
    }
    if ciphertext_with_tag.len() < SEAL_TAG_LEN {
        return Err(SealError::TagTooShort(ciphertext_with_tag.len()));
    }
    let total = SEAL_MAGIC.len() + 2 + nonce.len() + ciphertext_with_tag.len();
    if total > MAX_SEALED_LEN {
        return Err(SealError::TooLarge(total));
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&SEAL_MAGIC);
    out.push(SEAL_VERSION);
    out.push(nonce.len() as u8);
    out.extend_from_slice(nonce);
    out.extend_from_slice(ciphertext_with_tag);
    Ok(out)
}

/// Validate and split a sealed-secret blob. Accepts the versioned envelope and the legacy
/// Java format `[nonce_len][nonce][ciphertext+tag]`, so secrets sealed before the Rust hook
/// existed remain readable on the same device key.
pub(crate) fn decode_sealed(blob: &[u8]) -> Result<SealedBlob<'_>, SealError> {
    if blob.is_empty() {
        return Err(SealError::TooShort);
    }
    if blob.len() > MAX_SEALED_LEN {
        return Err(SealError::TooLarge(blob.len()));
    }
    if blob.starts_with(&SEAL_MAGIC) {
        if blob.len() < SEAL_MAGIC.len() + 2 {
            return Err(SealError::TooShort);
        }
        let version = blob[SEAL_MAGIC.len()];
        if version != SEAL_VERSION {
            return Err(SealError::UnsupportedVersion(version));
        }
        let nonce_len = usize::from(blob[SEAL_MAGIC.len() + 1]);
        if !valid_nonce_len(nonce_len) {
            return Err(SealError::BadNonceLength(nonce_len));
        }
        let header = SEAL_MAGIC.len() + 2 + nonce_len;
        if blob.len() < header {
            return Err(SealError::TooShort);
        }
        let payload = &blob[header..];
        if payload.len() < SEAL_TAG_LEN {
            return Err(SealError::TagTooShort(payload.len()));
        }
        return Ok(SealedBlob {
            version,
            nonce: &blob[SEAL_MAGIC.len() + 2..header],
            ciphertext: payload,
        });
    }
    // Legacy Java envelope: `[iv_len (u8)][iv][ciphertext+tag]`.
    let nonce_len = usize::from(blob[0]);
    if !valid_nonce_len(nonce_len) {
        return Err(SealError::BadNonceLength(nonce_len));
    }
    let header = 1 + nonce_len;
    if blob.len() < header {
        return Err(SealError::TooShort);
    }
    let payload = &blob[header..];
    if payload.len() < SEAL_TAG_LEN {
        return Err(SealError::TagTooShort(payload.len()));
    }
    Ok(SealedBlob {
        version: 0,
        nonce: &blob[1..header],
        ciphertext: payload,
    })
}

/// Whether `url` is an `https://` URL safe to hand to Android's browser: a non-empty host and
/// no whitespace or control characters (which `Intent`/`Uri` would otherwise reinterpret).
pub(crate) fn validate_https_url(url: &str) -> Result<&str, &'static str> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err("only https:// links can be opened");
    };
    if rest.is_empty() {
        return Err("the link has no host");
    }
    if url.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("the link contains whitespace or control characters");
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.starts_with(':') {
        return Err("the link has no host");
    }
    // Strip a numeric port if present and make sure a host remains.
    let host = authority
        .split_once(':')
        .map_or(authority, |(host, _port)| host);
    if host.is_empty() || host.bytes().all(|b| b == b'.') {
        return Err("the link has no host");
    }
    Ok(url)
}

/// Whether `name` is a relative asset path inside the APK's `assets/` (no NUL, no absolute path,
/// no `.`/`..` segments or empty segments).
pub(crate) fn asset_name_ok(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\0')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Parse a Java `InetAddress.getHostAddress()` string (possibly carrying an IPv6 scope such as
/// `fe80::1%wlan0`) into a port-53 socket address for SRV lookups.
pub(crate) fn parse_dns_socket(text: &str) -> Option<SocketAddr> {
    let ip = text.split('%').next()?.parse::<IpAddr>().ok()?;
    Some(SocketAddr::new(ip, 53))
}

/// Fallback library folder: find the loaded `libhorizon_android.so` in `/proc/self/maps` and
/// return its directory, used when `ApplicationInfo.nativeLibraryDir` is unavailable.
pub(crate) fn library_dir_from_maps(maps: &str) -> Option<PathBuf> {
    for line in maps.lines() {
        let Some(path) = line.split_whitespace().nth(5) else {
            continue;
        };
        let path = path.strip_suffix(" (deleted)").unwrap_or(path);
        if path.rsplit('/').next() == Some("libhorizon_android.so") {
            let path = std::path::Path::new(path);
            return path.parent().map(std::path::Path::to_path_buf);
        }
    }
    None
}

#[cfg(target_os = "android")]
mod imp {
    use super::*;
    use jni::JNIEnv;
    use jni::errors::Error as JniError;
    use jni::objects::{JByteArray, JObject, JObjectArray, JString, JValue};

    const FLAG_ACTIVITY_NEW_TASK: i32 = 0x1000_0000;
    /// `WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON`.
    const FLAG_KEEP_SCREEN_ON: i32 = 0x0000_0080;
    /// `ApplicationInfo.FLAG_DEBUGGABLE`.
    const FLAG_DEBUGGABLE: i32 = 0x0000_0002;
    const KEY_ALIAS: &str = "horizon-account";
    const KEY_STORE: &str = "AndroidKeyStore";
    const CIPHER: &str = "AES/GCM/NoPadding";
    const CIPHER_ENCRYPT_MODE: i32 = 1;
    const CIPHER_DECRYPT_MODE: i32 = 2;
    /// `KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT`.
    const PURPOSE_ENCRYPT_OR_DECRYPT: i32 = 3;

    enum Fail {
        Jni(JniError),
        Msg(String),
    }

    impl From<JniError> for Fail {
        fn from(error: JniError) -> Self {
            Self::Jni(error)
        }
    }

    impl fmt::Display for Fail {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Jni(error) => write!(f, "{error}"),
                Self::Msg(message) => f.write_str(message),
            }
        }
    }

    fn clear_exception(env: &mut JNIEnv<'_>) {
        if matches!(env.exception_check(), Ok(true)) {
            let _ = env.exception_clear();
        }
    }

    /// Read and clear the pending Java exception's class name, if any. Called before clearing
    /// the exception so errors such as `ActivityNotFoundException` or a missing Keystore
    /// provider carry a useful reason instead of a bare JNI error.
    fn exception_name(env: &mut JNIEnv<'_>) -> Option<String> {
        if !matches!(env.exception_check(), Ok(true)) {
            return None;
        }
        let throwable = env.exception_occurred().ok()?;
        if matches!(env.exception_check(), Ok(true)) {
            let _ = env.exception_clear();
        }
        let result = (|| -> jni::errors::Result<String> {
            let class = env.get_object_class(&throwable)?;
            let name = env
                .call_method(&class, "getName", "()Ljava/lang/String;", &[])?
                .l()?;
            if name.is_null() {
                return Ok("Java exception".into());
            }
            let name = JString::from(name);
            Ok(String::from(env.get_string(&name)?))
        })();
        clear_exception(env);
        result.ok()
    }

    fn finish<T>(
        env: &mut JNIEnv<'_>,
        result: Result<T, Fail>,
        operation: &str,
    ) -> Result<T, String> {
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let exception = exception_name(env);
                clear_exception(env);
                match (&error, exception) {
                    (Fail::Jni(jni), Some(name)) => Err(format!("{operation}: {jni} ({name})")),
                    (Fail::Jni(jni), None) => Err(format!("{operation}: {jni}")),
                    (Fail::Msg(message), _) => Err(format!("{operation}: {message}")),
                }
            }
        }
    }

    fn system_service<'local>(
        env: &mut JNIEnv<'local>,
        activity: &JObject<'_>,
        name: &str,
    ) -> jni::errors::Result<JObject<'local>> {
        let name = env.new_string(name)?;
        env.call_method(
            activity,
            "getSystemService",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[JValue::Object(&name)],
        )?
        .l()
    }

    fn string_array<'local>(
        env: &mut JNIEnv<'local>,
        values: &[&str],
    ) -> jni::errors::Result<JObjectArray<'local>> {
        let array =
            env.new_object_array(values.len() as i32, "java/lang/String", JObject::null())?;
        for (index, value) in values.iter().enumerate() {
            let value = env.new_string(value)?;
            env.set_object_array_element(&array, index as i32, &value)?;
        }
        Ok(array)
    }

    /// `ClipboardManager.getPrimaryClip().getItemAt(0).getText()`. Nulls/empty clips and
    /// `SecurityException` (background clipboard access) return `None`; exceptions are cleared.
    pub(crate) fn clipboard_get(env: &mut JNIEnv<'_>, activity: &JObject<'_>) -> Option<String> {
        let result = (|| -> Result<Option<String>, Fail> {
            let manager = system_service(env, activity, "clipboard")?;
            if manager.is_null() {
                return Ok(None);
            }
            let clip = env
                .call_method(
                    &manager,
                    "getPrimaryClip",
                    "()Landroid/content/ClipData;",
                    &[],
                )?
                .l()?;
            if clip.is_null() {
                return Ok(None);
            }
            let count = env.call_method(&clip, "getItemCount", "()I", &[])?.i()?;
            if count <= 0 {
                return Ok(None);
            }
            let item = env
                .call_method(
                    &clip,
                    "getItemAt",
                    "(I)Landroid/content/ClipData$Item;",
                    &[JValue::Int(0)],
                )?
                .l()?;
            if item.is_null() {
                return Ok(None);
            }
            let text = env
                .call_method(&item, "getText", "()Ljava/lang/CharSequence;", &[])?
                .l()?;
            if text.is_null() {
                return Ok(None);
            }
            let text = env
                .call_method(&text, "toString", "()Ljava/lang/String;", &[])?
                .l()?;
            if text.is_null() {
                return Ok(None);
            }
            let text = JString::from(text);
            Ok(Some(String::from(env.get_string(&text)?)))
        })();
        finish(env, result, "clipboard read").unwrap_or_default()
    }

    /// `ClipboardManager.setPrimaryClip(ClipData.newPlainText("VRustCraft", text))`.
    pub(crate) fn clipboard_set(env: &mut JNIEnv<'_>, activity: &JObject<'_>, text: &str) -> bool {
        let result = (|| -> Result<bool, Fail> {
            let manager = system_service(env, activity, "clipboard")?;
            if manager.is_null() {
                return Ok(false);
            }
            let label = env.new_string("VRustCraft")?;
            let value = env.new_string(text)?;
            let clip = env
                .call_static_method(
                    "android/content/ClipData",
                    "newPlainText",
                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                    &[JValue::Object(&label), JValue::Object(&value)],
                )?
                .l()?;
            if clip.is_null() {
                return Ok(false);
            }
            env.call_method(
                &manager,
                "setPrimaryClip",
                "(Landroid/content/ClipData;)V",
                &[JValue::Object(&clip)],
            )?;
            Ok(true)
        })();
        finish(env, result, "clipboard write").unwrap_or(false)
    }

    /// `Intent(Intent.ACTION_VIEW, Uri.parse(url))` with `FLAG_ACTIVITY_NEW_TASK` started from
    /// the Activity. Returns the failure reason (bad scheme, no browser, security) instead of
    /// crashing; exceptions are cleared.
    pub(crate) fn open_link(
        env: &mut JNIEnv<'_>,
        activity: &JObject<'_>,
        url: &str,
    ) -> Result<(), String> {
        let url = validate_https_url(url).map_err(str::to_owned)?;
        let result = (|| -> Result<(), Fail> {
            let url = env.new_string(url)?;
            let uri = env
                .call_static_method(
                    "android/net/Uri",
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&url)],
                )?
                .l()?;
            if uri.is_null() {
                return Err(Fail::Msg("Uri.parse returned null".into()));
            }
            let action = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            env.call_method(
                &intent,
                "addFlags",
                "(I)Landroid/content/Intent;",
                &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
            )?;
            env.call_method(
                activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[JValue::Object(&intent)],
            )?;
            Ok(())
        })();
        finish(env, result, "open link")
    }

    /// Framework `Window.addFlags(FLAG_KEEP_SCREEN_ON)` for active sign-in/download work.
    /// There is no Java foreground service in the no-dex APK; the screen stays on and the
    /// Activity is alive while it is foreground, but Android may still stop background work.
    pub(crate) fn keep_screen_on(
        env: &mut JNIEnv<'_>,
        activity: &JObject<'_>,
    ) -> Result<(), String> {
        let result = (|| -> Result<(), Fail> {
            let window = env
                .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
                .l()?;
            if window.is_null() {
                return Err(Fail::Msg("activity has no window".into()));
            }
            env.call_method(
                &window,
                "addFlags",
                "(I)V",
                &[JValue::Int(FLAG_KEEP_SCREEN_ON)],
            )?;
            Ok(())
        })();
        finish(env, result, "keep screen on")
    }

    /// `Context.getApplicationInfo().nativeLibraryDir` via framework JNI, falling back to the
    /// directory of the loaded `libhorizon_android.so` from `/proc/self/maps` when the field is
    /// empty or unreachable.
    pub(crate) fn library_dir(env: &mut JNIEnv<'_>, activity: &JObject<'_>) -> Option<PathBuf> {
        let result = (|| -> Result<String, Fail> {
            let info = env
                .call_method(
                    activity,
                    "getApplicationInfo",
                    "()Landroid/content/pm/ApplicationInfo;",
                    &[],
                )?
                .l()?;
            if info.is_null() {
                return Err(Fail::Msg("getApplicationInfo returned null".into()));
            }
            let dir = env
                .get_field(&info, "nativeLibraryDir", "Ljava/lang/String;")?
                .l()?;
            if dir.is_null() {
                return Err(Fail::Msg("nativeLibraryDir is null".into()));
            }
            let dir = JString::from(dir);
            Ok(String::from(env.get_string(&dir)?))
        })();
        match finish(env, result, "native library dir") {
            Ok(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
            _ => {
                let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
                library_dir_from_maps(&maps)
            }
        }
    }

    /// `Context.getExternalFilesDir(null)`: the app's own folder on shared storage
    /// (`Android/data/<package>/files`), writable without a storage permission. The import
    /// inbox lives inside it so packs/mods can be copied over USB or `adb push`.
    pub(crate) fn external_files_dir(
        env: &mut JNIEnv<'_>,
        activity: &JObject<'_>,
    ) -> Option<PathBuf> {
        let result = (|| -> Result<Option<String>, Fail> {
            let file = env
                .call_method(
                    activity,
                    "getExternalFilesDir",
                    "(Ljava/lang/String;)Ljava/io/File;",
                    &[JValue::Object(&JObject::null())],
                )?
                .l()?;
            if file.is_null() {
                return Ok(None);
            }
            let path = env
                .call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[])?
                .l()?;
            if path.is_null() {
                return Ok(None);
            }
            let path = JString::from(path);
            Ok(Some(String::from(env.get_string(&path)?)))
        })();
        match finish(env, result, "external files dir") {
            Ok(Some(dir)) if !dir.is_empty() => Some(PathBuf::from(dir)),
            _ => None,
        }
    }

    /// Resolve the app's active network DNS servers with framework `ConnectivityManager`/
    /// `LinkProperties`/`InetAddress`. Without `ACCESS_NETWORK_STATE` the call throws and this
    /// returns an empty list (SRV lookups then fall back to the system resolver).
    pub(crate) fn dns_servers(env: &mut JNIEnv<'_>, activity: &JObject<'_>) -> Vec<SocketAddr> {
        let result = (|| -> Result<Vec<SocketAddr>, Fail> {
            let manager = system_service(env, activity, "connectivity")?;
            if manager.is_null() {
                return Ok(Vec::new());
            }
            let network = env
                .call_method(&manager, "getActiveNetwork", "()Landroid/net/Network;", &[])?
                .l()?;
            if network.is_null() {
                return Ok(Vec::new());
            }
            let link = env
                .call_method(
                    &manager,
                    "getLinkProperties",
                    "(Landroid/net/Network;)Landroid/net/LinkProperties;",
                    &[JValue::Object(&network)],
                )?
                .l()?;
            if link.is_null() {
                return Ok(Vec::new());
            }
            let list = env
                .call_method(&link, "getDnsServers", "()Ljava/util/List;", &[])?
                .l()?;
            if list.is_null() {
                return Ok(Vec::new());
            }
            let count = env
                .call_method(&list, "size", "()I", &[])?
                .i()?
                .clamp(0, 16);
            let mut servers = Vec::new();
            for index in 0..count {
                let address = env
                    .call_method(&list, "get", "(I)Ljava/lang/Object;", &[JValue::Int(index)])?
                    .l()?;
                if address.is_null() {
                    continue;
                }
                let text = env
                    .call_method(&address, "getHostAddress", "()Ljava/lang/String;", &[])?
                    .l()?;
                if text.is_null() {
                    continue;
                }
                let text = JString::from(text);
                let text: String = String::from(env.get_string(&text)?);
                if let Some(server) = parse_dns_socket(&text) {
                    servers.push(server);
                }
            }
            Ok(servers)
        })();
        finish(env, result, "DNS servers").unwrap_or_default()
    }

    /// Package `versionName` and whether this is a non-debuggable (release) build, read from
    /// framework `PackageManager`/`ApplicationInfo` methods directly.
    pub(crate) fn app_version(
        env: &mut JNIEnv<'_>,
        activity: &JObject<'_>,
    ) -> Option<(String, bool)> {
        let result = (|| -> Result<Option<(String, bool)>, Fail> {
            let package = env
                .call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?
                .l()?;
            if package.is_null() {
                return Ok(None);
            }
            let manager = env
                .call_method(
                    activity,
                    "getPackageManager",
                    "()Landroid/content/pm/PackageManager;",
                    &[],
                )?
                .l()?;
            if manager.is_null() {
                return Ok(None);
            }
            let info = env
                .call_method(
                    &manager,
                    "getPackageInfo",
                    "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
                    &[JValue::Object(&package), JValue::Int(0)],
                )?
                .l()?;
            if info.is_null() {
                return Ok(None);
            }
            let version = env
                .get_field(&info, "versionName", "Ljava/lang/String;")?
                .l()?;
            let app_info = env
                .call_method(
                    activity,
                    "getApplicationInfo",
                    "()Landroid/content/pm/ApplicationInfo;",
                    &[],
                )?
                .l()?;
            let flags = if app_info.is_null() {
                0
            } else {
                env.get_field(&app_info, "flags", "I")?.i()?
            };
            let release = (flags & FLAG_DEBUGGABLE) == 0;
            let name = if version.is_null() {
                String::new()
            } else {
                let version = JString::from(version);
                String::from(env.get_string(&version)?)
            };
            if name.is_empty() {
                Ok(None)
            } else {
                Ok(Some((name, release)))
            }
        })();
        finish(env, result, "app version").unwrap_or(None)
    }

    /// The display's fastest supported refresh rate in Hz (`Display.getSupportedModes()`),
    /// trying `Activity.getDisplay()` then `WindowManager.getDefaultDisplay()`. Returns 0 when
    /// unknown or on any framework error.
    pub(crate) fn max_refresh_rate(env: &mut JNIEnv<'_>, activity: &JObject<'_>) -> f32 {
        let result = (|| -> Result<f32, Fail> {
            let display = match env
                .call_method(activity, "getDisplay", "()Landroid/view/Display;", &[])
                .and_then(|value| value.l())
            {
                Ok(display) if !display.is_null() => display,
                other => {
                    if let Err(_error) = other {
                        clear_exception(env);
                    }
                    let window_manager = env
                        .call_method(
                            activity,
                            "getWindowManager",
                            "()Landroid/view/WindowManager;",
                            &[],
                        )?
                        .l()?;
                    if window_manager.is_null() {
                        return Ok(0.0);
                    }
                    env.call_method(
                        &window_manager,
                        "getDefaultDisplay",
                        "()Landroid/view/Display;",
                        &[],
                    )?
                    .l()?
                }
            };
            if display.is_null() {
                return Ok(0.0);
            }
            let modes = env
                .call_method(
                    &display,
                    "getSupportedModes",
                    "()[Landroid/view/Display$Mode;",
                    &[],
                )?
                .l()?;
            if modes.is_null() {
                return Ok(0.0);
            }
            let modes = JObjectArray::from(modes);
            let count = env.get_array_length(&modes)?;
            let mut best = 0.0f32;
            for index in 0..count {
                let mode = env.get_object_array_element(&modes, index)?;
                if mode.is_null() {
                    continue;
                }
                let rate = env.call_method(&mode, "getRefreshRate", "()F", &[])?.f()?;
                if rate.is_finite() && rate > best {
                    best = rate;
                }
            }
            Ok(best)
        })();
        finish(env, result, "refresh rate").unwrap_or(0.0)
    }

    fn secret_key<'local>(env: &mut JNIEnv<'local>) -> Result<JObject<'local>, Fail> {
        let algorithm = env.new_string(KEY_STORE)?;
        let store = env
            .call_static_method(
                "java/security/KeyStore",
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/KeyStore;",
                &[JValue::Object(&algorithm)],
            )?
            .l()?;
        if store.is_null() {
            return Err(Fail::Msg("KeyStore.getInstance returned null".into()));
        }
        env.call_method(
            &store,
            "load",
            "(Ljava/security/KeyStore$LoadStoreParameter;)V",
            &[JValue::Object(&JObject::null())],
        )?;
        let alias = env.new_string(KEY_ALIAS)?;
        let key = env
            .call_method(
                &store,
                "getKey",
                "(Ljava/lang/String;[C)Ljava/security/Key;",
                &[JValue::Object(&alias), JValue::Object(&JObject::null())],
            )?
            .l()?;
        if !key.is_null() {
            if env.is_instance_of(&key, "javax/crypto/SecretKey")? {
                return Ok(key);
            }
            return Err(Fail::Msg("the Keystore entry is not a SecretKey".into()));
        }
        let aes = env.new_string("AES")?;
        let provider = env.new_string(KEY_STORE)?;
        let generator = env
            .call_static_method(
                "javax/crypto/KeyGenerator",
                "getInstance",
                "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
                &[JValue::Object(&aes), JValue::Object(&provider)],
            )?
            .l()?;
        if generator.is_null() {
            return Err(Fail::Msg("KeyGenerator.getInstance returned null".into()));
        }
        let alias = env.new_string(KEY_ALIAS)?;
        let builder = env.new_object(
            "android/security/keystore/KeyGenParameterSpec$Builder",
            "(Ljava/lang/String;I)V",
            &[
                JValue::Object(&alias),
                JValue::Int(PURPOSE_ENCRYPT_OR_DECRYPT),
            ],
        )?;
        let modes = string_array(env, &["GCM"])?;
        env.call_method(
            &builder,
            "setBlockModes",
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Object(&modes)],
        )?;
        let paddings = string_array(env, &["NoPadding"])?;
        env.call_method(
            &builder,
            "setEncryptionPaddings",
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Object(&paddings)],
        )?;
        env.call_method(
            &builder,
            "setKeySize",
            "(I)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Int(256)],
        )?;
        let spec = env
            .call_method(
                &builder,
                "build",
                "()Landroid/security/keystore/KeyGenParameterSpec;",
                &[],
            )?
            .l()?;
        if spec.is_null() {
            return Err(Fail::Msg("KeyGenParameterSpec.build returned null".into()));
        }
        env.call_method(
            &generator,
            "init",
            "(Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[JValue::Object(&spec)],
        )?;
        let key = env
            .call_method(&generator, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?
            .l()?;
        if key.is_null() {
            return Err(Fail::Msg("KeyGenerator.generateKey returned null".into()));
        }
        Ok(key)
    }

    /// Seal `data` with the Android Keystore AES key (AES-256-GCM, 128-bit tag) and wrap the
    /// IV/ciphertext in the versioned envelope. Returns a clear error when the Keystore or key
    /// generation is unavailable; never a fake empty result.
    pub(crate) fn seal_secret(env: &mut JNIEnv<'_>, data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() > MAX_SEALED_LEN - SEAL_MAGIC.len() - 2 - MAX_NONCE_LEN - SEAL_TAG_LEN {
            return Err("seal secret: input is too large".into());
        }
        let result = (|| -> Result<Vec<u8>, Fail> {
            let key = secret_key(env)?;
            let transformation = env.new_string(CIPHER)?;
            let cipher = env
                .call_static_method(
                    "javax/crypto/Cipher",
                    "getInstance",
                    "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                    &[JValue::Object(&transformation)],
                )?
                .l()?;
            if cipher.is_null() {
                return Err(Fail::Msg("Cipher.getInstance returned null".into()));
            }
            env.call_method(
                &cipher,
                "init",
                "(ILjava/security/Key;)V",
                &[JValue::Int(CIPHER_ENCRYPT_MODE), JValue::Object(&key)],
            )?;
            let iv_obj = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
            if iv_obj.is_null() {
                return Err(Fail::Msg("Cipher.getIV returned null".into()));
            }
            let nonce = env.convert_byte_array(JByteArray::from(iv_obj))?;
            let input = env.byte_array_from_slice(data)?;
            let sealed = env
                .call_method(&cipher, "doFinal", "([B)[B", &[JValue::Object(&input)])?
                .l()?;
            if sealed.is_null() {
                return Err(Fail::Msg("Cipher.doFinal returned null".into()));
            }
            let ciphertext = env.convert_byte_array(JByteArray::from(sealed))?;
            encode_sealed(&nonce, &ciphertext).map_err(|error| Fail::Msg(error.to_string()))
        })();
        finish(env, result, "seal secret")
    }

    /// Open a sealed secret written by [`seal_secret`] or the legacy Java format, using the
    /// same Android Keystore AES key. Short/invalid blobs return a clear error before any
    /// ciphertext is decrypted.
    pub(crate) fn open_secret(env: &mut JNIEnv<'_>, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let blob = decode_sealed(sealed).map_err(|error| format!("open secret: {error}"))?;
        let result = (|| -> Result<Vec<u8>, Fail> {
            let key = secret_key(env)?;
            let transformation = env.new_string(CIPHER)?;
            let cipher = env
                .call_static_method(
                    "javax/crypto/Cipher",
                    "getInstance",
                    "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                    &[JValue::Object(&transformation)],
                )?
                .l()?;
            if cipher.is_null() {
                return Err(Fail::Msg("Cipher.getInstance returned null".into()));
            }
            let nonce = env.byte_array_from_slice(blob.nonce)?;
            let spec = env.new_object(
                "javax/crypto/spec/GCMParameterSpec",
                "(I[B)V",
                &[JValue::Int(128), JValue::Object(&nonce)],
            )?;
            env.call_method(
                &cipher,
                "init",
                "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                &[
                    JValue::Int(CIPHER_DECRYPT_MODE),
                    JValue::Object(&key),
                    JValue::Object(&spec),
                ],
            )?;
            let payload = env.byte_array_from_slice(blob.ciphertext)?;
            let plain = env
                .call_method(&cipher, "doFinal", "([B)[B", &[JValue::Object(&payload)])?
                .l()?;
            if plain.is_null() {
                return Err(Fail::Msg("Cipher.doFinal returned null".into()));
            }
            let plain = env.convert_byte_array(JByteArray::from(plain))?;
            if plain.len() > MAX_SEALED_LEN {
                return Err(Fail::Msg("opened secret is too large".into()));
            }
            Ok(plain)
        })();
        finish(env, result, "open secret")
    }

    /// A controller's USB vendor id (`InputDevice.getDevice(id).getVendorId()`), framework JNI.
    pub(crate) fn pad_vendor(env: &mut JNIEnv<'_>, device: i32) -> Option<u16> {
        let result = (|| -> Result<Option<u16>, Fail> {
            let input = env
                .call_static_method(
                    "android/view/InputDevice",
                    "getDevice",
                    "(I)Landroid/view/InputDevice;",
                    &[JValue::Int(device)],
                )?
                .l()?;
            if input.is_null() {
                return Ok(None);
            }
            let vendor = env.call_method(&input, "getVendorId", "()I", &[])?.i()?;
            Ok(u16::try_from(vendor).ok().filter(|vendor| *vendor != 0))
        })();
        finish(env, result, "pad vendor").unwrap_or(None)
    }

    /// A controller's name (`InputDevice.getDevice(id).getName()`), framework JNI.
    pub(crate) fn pad_name(env: &mut JNIEnv<'_>, device: i32) -> Option<String> {
        let result = (|| -> Result<Option<String>, Fail> {
            let input = env
                .call_static_method(
                    "android/view/InputDevice",
                    "getDevice",
                    "(I)Landroid/view/InputDevice;",
                    &[JValue::Int(device)],
                )?
                .l()?;
            if input.is_null() {
                return Ok(None);
            }
            let name = env
                .call_method(&input, "getName", "()Ljava/lang/String;", &[])?
                .l()?;
            if name.is_null() {
                return Ok(None);
            }
            let name = JString::from(name);
            Ok(Some(String::from(env.get_string(&name)?)))
        })();
        finish(env, result, "pad name").unwrap_or(None)
    }
}

#[cfg(target_os = "android")]
pub(crate) use imp::{
    app_version, clipboard_get, clipboard_set, dns_servers, external_files_dir, keep_screen_on,
    library_dir, max_refresh_rate, open_link, open_secret, pad_name, pad_vendor, seal_secret,
};

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    const TAG: [u8; 16] = [0x5a; 16];

    fn payload() -> Vec<u8> {
        let mut payload = b"ciphertext".to_vec();
        payload.extend_from_slice(&TAG);
        payload
    }

    #[test]
    fn sealed_envelope_round_trips_fields() {
        let payload = payload();
        let blob = encode_sealed(&NONCE, &payload).expect("valid nonce and tag");
        assert_eq!(&blob[..4], b"SLSB");
        assert_eq!(blob[4], SEAL_VERSION);
        assert_eq!(usize::from(blob[5]), NONCE.len());
        let decoded = decode_sealed(&blob).expect("encoded blob decodes");
        assert_eq!(decoded.version, SEAL_VERSION);
        assert_eq!(decoded.nonce, NONCE);
        assert_eq!(decoded.ciphertext, payload.as_slice());
    }

    #[test]
    fn legacy_java_envelope_still_decodes() {
        let mut legacy = vec![NONCE.len() as u8];
        legacy.extend_from_slice(&NONCE);
        let payload = payload();
        legacy.extend_from_slice(&payload);
        let decoded = decode_sealed(&legacy).expect("legacy Java blob decodes");
        assert_eq!(decoded.version, 0);
        assert_eq!(decoded.nonce, NONCE);
        assert_eq!(decoded.ciphertext, payload.as_slice());
    }

    #[test]
    fn sealed_envelope_rejects_bad_lengths_and_versions() {
        let payload = payload();
        for bad in [0usize, 11, 17] {
            let nonce = vec![0u8; bad];
            assert_eq!(
                encode_sealed(&nonce, &payload),
                Err(SealError::BadNonceLength(bad))
            );
            let mut blob = vec![bad as u8];
            blob.extend_from_slice(&nonce);
            blob.extend_from_slice(&payload);
            assert_eq!(decode_sealed(&blob), Err(SealError::BadNonceLength(bad)));
        }
        for short in [0usize, 15] {
            assert_eq!(
                encode_sealed(&NONCE, &vec![0u8; short]),
                Err(SealError::TagTooShort(short))
            );
        }
        assert_eq!(decode_sealed(&[]), Err(SealError::TooShort));
        assert_eq!(decode_sealed(b"SLSB"), Err(SealError::TooShort));
        let mut unknown = encode_sealed(&NONCE, &payload).unwrap();
        unknown[4] = 2;
        assert_eq!(
            decode_sealed(&unknown),
            Err(SealError::UnsupportedVersion(2))
        );
        let mut short_tag = encode_sealed(&NONCE, &payload).unwrap();
        short_tag.truncate(6 + NONCE.len() + 15);
        assert_eq!(decode_sealed(&short_tag), Err(SealError::TagTooShort(15)));
        let mut no_payload = b"SLSB\x01\x0c".to_vec();
        no_payload.extend_from_slice(&NONCE);
        assert_eq!(decode_sealed(&no_payload), Err(SealError::TagTooShort(0)));
        let huge = vec![0u8; MAX_SEALED_LEN + 1];
        assert_eq!(decode_sealed(&huge), Err(SealError::TooLarge(huge.len())));
    }

    #[test]
    fn sealed_envelope_rejects_truncated_nonce() {
        let mut blob = b"SLSB\x01\x0c".to_vec();
        blob.extend_from_slice(&NONCE[..4]);
        assert_eq!(decode_sealed(&blob), Err(SealError::TooShort));
    }

    #[test]
    fn https_urls_require_scheme_and_host() {
        for ok in [
            "https://account.ely.by/register",
            "https://example.com/path?q=1#frag",
            "https://example.com:8443/x",
        ] {
            assert_eq!(validate_https_url(ok), Ok(ok));
        }
        for bad in [
            "",
            "http://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://?q=1",
            "https://#frag",
            "https://user@:443/",
            "https://example.com/with space",
            "https://example.com/\nnext",
            "https://./",
        ] {
            assert!(validate_https_url(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn asset_names_are_relative_and_contained() {
        for ok in [
            "prepare-kit.zip",
            "lowbudget.zip",
            "assets/horizon-visuals.zip",
        ] {
            assert!(asset_name_ok(ok), "should accept {ok:?}");
        }
        for bad in [
            "",
            "/prepare-kit.zip",
            "../secret",
            "a/../b",
            "a//b",
            "a\0b",
            "./a",
        ] {
            assert!(!asset_name_ok(bad), "should reject {bad:?}");
        }
    }

    #[test]
    fn dns_servers_parse_ipv4_and_scoped_ipv6() {
        assert_eq!(
            parse_dns_socket("8.8.8.8"),
            Some(SocketAddr::new(IpAddr::from([8, 8, 8, 8]), 53))
        );
        assert_eq!(
            parse_dns_socket("fe80::1%wlan0"),
            Some("[fe80::1]:53".parse().unwrap())
        );
        assert_eq!(parse_dns_socket("not an address"), None);
        assert_eq!(parse_dns_socket(""), None);
    }

    #[test]
    fn maps_fallback_finds_loaded_library_directory() {
        let maps = "\
7f0000000000-7f0000100000 r-xp 00000000 fd:01 123 /system/lib64/libc.so
7f1000000000-7f1000200000 r-xp 00000000 fd:01 456 /data/app/~~abc==/dev.vrustcraft-xyz/lib/arm64/libhorizon_android.so
";
        assert_eq!(
            library_dir_from_maps(maps),
            Some(PathBuf::from(
                "/data/app/~~abc==/dev.vrustcraft-xyz/lib/arm64"
            ))
        );
        let deleted = "\
7f1000000000-7f1000200000 r-xp 00000000 fd:01 456 /data/app/x/lib/arm64/libhorizon_android.so (deleted)
";
        assert_eq!(
            library_dir_from_maps(deleted),
            Some(PathBuf::from("/data/app/x/lib/arm64"))
        );
        assert_eq!(library_dir_from_maps(""), None);
        assert_eq!(
            library_dir_from_maps("7f0-7f1 r-xp 0 fd:01 1 /system/lib64/libc.so\n"),
            None
        );
    }
}
