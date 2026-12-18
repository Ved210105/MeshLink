import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.meshlink"
    compileSdk = 34

    defaultConfig {
        applicationId = "dev.meshlink"
        minSdk = 29
        targetSdk = 34
        versionCode = 2
        versionName = "0.2.0"
    }

    flavorDimensions += "dist"
    productFlavors {
        create("play") {
            dimension = "dist"
        }
        create("full") {
            dimension = "dist"
        }
    }

    signingConfigs {
        create("release") {
            // Signing secrets live in android-app/keystore.properties (git-ignored) or env vars.
            val props = Properties()
            val propsFile = rootProject.file("keystore.properties")
            if (propsFile.exists()) propsFile.inputStream().use { props.load(it) }
            fun secret(key: String, env: String): String? =
                props.getProperty(key)?.takeIf { it.isNotBlank() }
                    ?: System.getenv(env)?.takeIf { it.isNotBlank() }

            val ks = rootProject.file(secret("storeFile", "MESHLINK_KEYSTORE") ?: "meshlink-release.jks")
            val storePass = secret("storePassword", "MESHLINK_STORE_PASSWORD")
            val keyPass = secret("keyPassword", "MESHLINK_KEY_PASSWORD")
            // A file alone is insufficient. Keep local and CI release builds unsigned.
            if (ks.isFile && storePass != null && keyPass != null) {
                storeFile = ks
                storePassword = storePass
                keyAlias = secret("keyAlias", "MESHLINK_KEY_ALIAS") ?: "meshlink"
                keyPassword = keyPass
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            if (signingConfigs.getByName("release").storeFile != null) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            isMinifyEnabled = false
        }
    }

    // Per-ABI split keeps APK ≤ 10 MB (AGENTS.md §1).
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.kotlinx.coroutines.android)

    // UI process only (never referenced from :svc)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.ui.tooling.preview)

    // On-device QR scanner (no CAMERA permission required; AGENTS.md §2)
    implementation(libs.play.services.code.scanner)
    // Upgrade transitive fragment dependency for ActivityResultContracts compatibility
    implementation("androidx.fragment:fragment-ktx:1.8.5")

    // UniFFI native library loader
    implementation(libs.jna) { artifact { type = "aar" } }

    testImplementation(libs.junit)
}

tasks.register<Exec>("buildRustFfi") {
    workingDir = rootProject.projectDir.parentFile
    commandLine(
        "cargo", "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "-o", "android-app/app/src/main/jniLibs",
        "build", "--release", "-p", "meshlink-ffi"
    )
}
