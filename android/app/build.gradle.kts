plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "id.acecircle.lightmusic"
    compileSdk = 34

    defaultConfig {
        applicationId = "id.acecircle.lightmusic"
        // Android 7.0+: covers 32-bit (armeabi-v7a / x86) and 64-bit
        // (arm64-v8a / x86_64) devices. The app ships no native code,
        // so one universal APK runs on every ABI.
        minSdk = 24
        targetSdk = 34
        versionCode = 16
        versionName = "0.1.15"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    packaging {
        resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
}

dependencies {
    // QR code generation for Login Sync. Everything else is the
    // Android framework (Views, MediaPlayer, MediaSession) and the
    // Kotlin standard library: no Compose, no AndroidX, no Media3,
    // so the APK and RAM footprint stay small.
    implementation("com.google.zxing:core:3.5.3")
}
