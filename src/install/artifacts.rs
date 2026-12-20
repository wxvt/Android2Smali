use crate::core::error::{AppError, AppResult};
use crate::core::paths::{
    MANAGED_ANDROID_BUILD_TOOLS, MANAGED_ANDROID_PLATFORM, MANAGED_APKTOOL_VERSION,
    MANAGED_BAKSMALI_VERSION, MANAGED_SABLE_ANDROID_PLATFORM, MANAGED_SMALI_VERSION,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// A ZIP archive that should be extracted.
    Zip,
    /// A gzip-compressed tar archive that should be extracted.
    TarGz,
    /// A JAR file that is used directly by Java.
    Jar,
}

#[derive(Debug, Clone, Copy)]
pub struct Artifact {
    pub component: &'static str,
    pub version: &'static str,
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
    pub format: ArchiveFormat,
}

const KOTLIN_COMPILER_ZIP: Artifact = Artifact {
    component: "kotlinc",
    version: "2.5.0",
    file_name: "kotlin-compiler-2.5.0.zip",
    url: "https://github.com/JetBrains/kotlin/releases/download/v2.5.0/kotlin-compiler-2.5.0.zip",
    sha256: "eed3e0c994d7588d27f74e80c5623a97118006d78ed2c5bb756af97903815a27",
    size: 91_490_731,
    format: ArchiveFormat::Zip,
};

const BAKSMALI_JAR: Artifact = Artifact {
    component: "baksmali",
    version: MANAGED_BAKSMALI_VERSION,
    file_name: "baksmali-3.0.10-fat.jar",
    url: "https://github.com/baksmali/smali/releases/download/3.0.10/baksmali-3.0.10-fat.jar",
    sha256: "37ae4a41a8886e15c20b8362fa4250f96bbdb55e1a608199ad8b5dff068b588f",
    size: 4_447_943,
    format: ArchiveFormat::Jar,
};

const SMALI_JAR: Artifact = Artifact {
    component: "smali",
    version: MANAGED_SMALI_VERSION,
    file_name: "smali-3.0.10-fat.jar",
    url: "https://github.com/baksmali/smali/releases/download/3.0.10/smali-3.0.10-fat.jar",
    sha256: "32fa0e88a6c397b3922201adf5f3e534fbaed5a663c71d0c558c3ddce0af844a",
    size: 5_384_623,
    format: ArchiveFormat::Jar,
};

const APKTOOL_JAR: Artifact = Artifact {
    component: "apktool",
    version: MANAGED_APKTOOL_VERSION,
    file_name: "apktool_3.0.3.jar",
    url: "https://github.com/iBotPeaches/Apktool/releases/download/v3.0.3/apktool_3.0.3.jar",
    sha256: "dbf930b076c6b9be08d57c449cacefc3bdd6b71ebd59b3066fc0e1f5b14f9423",
    size: 15_478_013,
    format: ArchiveFormat::Jar,
};

const ANDROID_PLATFORM_ZIP: Artifact = Artifact {
    component: "android-platform",
    version: MANAGED_ANDROID_PLATFORM,
    file_name: "platform-35_r02.zip",
    url: "https://dl.google.com/android/repository/platform-35_r02.zip",
    sha256: "0988cacad01b38a18a47bac14a0695f246bc76c1b06c0eeb8eb0dc825ab0c8e0",
    size: 64_273_788,
    format: ArchiveFormat::Zip,
};

/// Sable's mirror of the Android 37 platform API definitions (`android.jar`).
///
/// The URL is pinned alongside its size and SHA-256 so installation never
/// executes or extracts an unverified download. The vendored copy under
/// `vendor/AndroidSDKPlatforms/API_37/android.jar` has the same checksum and
/// is used as a compile-time API fallback by Kotlin-to-Smali translation.
const SABLE_ANDROID_37_JAR: Artifact = Artifact {
    component: "android-platform",
    version: MANAGED_SABLE_ANDROID_PLATFORM,
    file_name: "android-37.jar",
    url: "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar",
    sha256: "bf1b4387cc7ca94fc6ef684f040d9d16fbf16248e181819f020736ea2053f177",
    size: 43_044_472,
    format: ArchiveFormat::Jar,
};

const PINNED_ANDROID_PLATFORMS: [Artifact; 2] = [ANDROID_PLATFORM_ZIP, SABLE_ANDROID_37_JAR];

/// Returns the pinned Temurin JDK 21 archive for the current target platform.
pub fn jdk() -> AppResult<Artifact> {
    let artifact = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Artifact {
            component: "jdk",
            version: "21.0.13.1+2",
            file_name: "OpenJDK21U-jdk_x64_windows_hotspot_21.0.13.1_2.zip",
            url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_windows_hotspot_21.0.13.1_2.zip",
            sha256: "bbebea1469996b276683c9299c227b294f85c847039c82633218186a4ad4fbf2",
            size: 205_447_663,
            format: ArchiveFormat::Zip,
        }
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        Artifact {
            component: "jdk",
            version: "21.0.12.1+1",
            file_name: "OpenJDK21U-jdk_aarch64_windows_hotspot_21.0.12.1_1.zip",
            url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.12.1%2B1/OpenJDK21U-jdk_aarch64_windows_hotspot_21.0.12.1_1.zip",
            sha256: "ccf2e51f527d542a70ba5794a600d3aac04b4e967950e227834c7566cb1bec7b",
            size: 192_680_862,
            format: ArchiveFormat::Zip,
        }
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Artifact {
            component: "jdk",
            version: "21.0.13.1+2",
            file_name: "OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz",
            url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz",
            sha256: "bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e",
            size: 207_869_899,
            format: ArchiveFormat::TarGz,
        }
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Artifact {
            component: "jdk",
            version: "21.0.13.1+2",
            file_name: "OpenJDK21U-jdk_aarch64_linux_hotspot_21.0.13.1_2.tar.gz",
            url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_aarch64_linux_hotspot_21.0.13.1_2.tar.gz",
            sha256: "8c72816a6b308842d5ed1f13e5826b69c567da4784f7238d7e800efa71fe54b1",
            size: 206_031_041,
            format: ArchiveFormat::TarGz,
        }
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Artifact {
            component: "jdk",
            version: "21.0.13.1+2",
            file_name: "OpenJDK21U-jdk_x64_mac_hotspot_21.0.13.1_2.tar.gz",
            url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_mac_hotspot_21.0.13.1_2.tar.gz",
            sha256: "1b5eff1741bb83d32e2e19aade71452bb42e40f047c01d3e178d438304c9a26d",
            size: 193_986_883,
            format: ArchiveFormat::TarGz,
        }
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Artifact {
            component: "jdk",
            version: "21.0.13.1+2",
            file_name: "OpenJDK21U-jdk_aarch64_mac_hotspot_21.0.13.1_2.tar.gz",
            url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_aarch64_mac_hotspot_21.0.13.1_2.tar.gz",
            sha256: "48067f2b7c958ed104a9d8a5749be7d25220b0a356b4d2d1bcfaab3e16ad0b14",
            size: 199_772_678,
            format: ArchiveFormat::TarGz,
        }
    } else {
        return Err(AppError::install(
            "no verified managed JDK archive is available for this operating system and architecture; install a JDK and set JAVA_HOME",
        ));
    };
    Ok(artifact)
}

pub fn kotlin() -> Artifact {
    KOTLIN_COMPILER_ZIP
}

pub fn baksmali() -> Artifact {
    BAKSMALI_JAR
}

pub fn smali() -> Artifact {
    SMALI_JAR
}

pub fn apktool() -> Artifact {
    APKTOOL_JAR
}

/// Returns the pinned artifact for a supported managed platform name.
pub fn android_platform_artifact(requested: &str) -> Option<Artifact> {
    PINNED_ANDROID_PLATFORMS
        .into_iter()
        .find(|artifact| artifact.version == requested)
}

/// Enumerates the pinned Android platform sources in one pass and returns the highest API level.
pub fn highest_android_platform_artifact() -> Artifact {
    PINNED_ANDROID_PLATFORMS
        .into_iter()
        .max_by_key(|artifact| platform_api_level(artifact.version))
        .unwrap_or(SABLE_ANDROID_37_JAR)
}

/// Lists all pinned managed Android platform artifacts, highest API first.
pub fn pinned_android_platforms_desc() -> Vec<Artifact> {
    let mut artifacts = PINNED_ANDROID_PLATFORMS.to_vec();
    artifacts.sort_by_key(|artifact| std::cmp::Reverse(platform_api_level(artifact.version)));
    artifacts
}

fn platform_api_level(version: &str) -> u32 {
    version
        .strip_prefix("android-")
        .and_then(|digits| digits.parse::<u32>().ok())
        .unwrap_or(0)
}

/// Returns the pinned Android Build Tools archive for the current target platform.
pub fn android_build_tools() -> AppResult<Artifact> {
    let artifact = if cfg!(target_os = "windows") {
        Artifact {
            component: "android-build-tools",
            version: MANAGED_ANDROID_BUILD_TOOLS,
            file_name: "build-tools_r35_windows.zip",
            url: "https://dl.google.com/android/repository/build-tools_r35_windows.zip",
            sha256: "5753c679a1b90bcf6fbc9945a2ce39dfb9e74f1df0831a1e1866ae5b594326f0",
            size: 59_878_107,
            format: ArchiveFormat::Zip,
        }
    } else if cfg!(target_os = "linux") {
        Artifact {
            component: "android-build-tools",
            version: MANAGED_ANDROID_BUILD_TOOLS,
            file_name: "build-tools_r35_linux.zip",
            url: "https://dl.google.com/android/repository/build-tools_r35_linux.zip",
            sha256: "bd3a4966912eb8b30ed0d00b0cda6b6543b949d5ffe00bea54c04c81e1561d88",
            size: 61_958_799,
            format: ArchiveFormat::Zip,
        }
    } else if cfg!(target_os = "macos") {
        Artifact {
            component: "android-build-tools",
            version: MANAGED_ANDROID_BUILD_TOOLS,
            file_name: "build-tools_r35_macosx.zip",
            url: "https://dl.google.com/android/repository/build-tools_r35_macosx.zip",
            sha256: "530cdbd1ec315e1477624d7ed2f0f2962108d69f36eddba5894cef9ea2cedb48",
            size: 76_857_898,
            format: ArchiveFormat::Zip,
        }
    } else {
        return Err(AppError::install(
            "no verified managed Android Build Tools archive is available for this operating system",
        ));
    };
    Ok(artifact)
}

#[cfg(test)]
mod tests {
    use super::{
        android_platform_artifact, highest_android_platform_artifact, pinned_android_platforms_desc,
    };

    #[test]
    fn highest_pinned_platform_is_verified_sable_android_37() {
        let highest = highest_android_platform_artifact();
        assert_eq!(highest.version, "android-37");
        assert_eq!(highest.size, 43_044_472);
        assert_eq!(
            highest.url,
            "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar"
        );
        assert_eq!(
            highest.sha256,
            "bf1b4387cc7ca94fc6ef684f040d9d16fbf16248e181819f020736ea2053f177"
        );
    }

    #[test]
    fn platform_lookup_supports_sable_37_and_google_35() {
        let sable = android_platform_artifact("android-37").unwrap();
        assert_eq!(
            sable.url,
            "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar"
        );
        assert_eq!(sable.file_name, "android-37.jar");
        let google = android_platform_artifact("android-35").unwrap();
        assert!(google.url.contains("dl.google.com"));
        assert!(android_platform_artifact("android-38").is_none());
        let versions: Vec<&str> = pinned_android_platforms_desc()
            .iter()
            .map(|artifact| artifact.version)
            .collect();
        assert_eq!(versions, vec!["android-37", "android-35"]);
    }
}
