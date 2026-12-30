plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "com.wcmusic.app"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        // TODO: Specify your own unique Application ID (https://developer.android.com/studio/build/application-id.html).
        applicationId = "com.wcmusic.app"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    // CI 在编译后单独签名，Gradle 和构建依赖无需接触发布密钥。
    if (System.getenv("WCMUSIC_SIGN_AFTER_BUILD") != "true") {
        val signingDir = File(System.getProperty("user.home"), ".android/wcmusic-release")
        val passwordFile = signingDir.resolve("password")
        val releaseSigning = signingConfigs.create("release") {
            storeFile = signingDir.resolve("release.p12")
            storeType = "PKCS12"
            keyAlias = "wcmusic"
            storePassword = passwordFile.takeIf { it.isFile }?.readText()?.trim().orEmpty()
            keyPassword = storePassword
        }
        buildTypes.getByName("release").signingConfig = releaseSigning
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

dependencies {
    implementation("androidx.media3:media3-exoplayer:1.6.1")
    implementation("androidx.core:core-ktx:1.13.1")
}

val buildRustCore by tasks.registering(Exec::class) {
    group = "build"
    description = "Builds the arm64 WCMusic Rust core with cargo-ndk"
    workingDir("../../native/wcmusic_core")
    commandLine(
        "cargo",
        "ndk",
        "-t",
        "arm64-v8a",
        "-o",
        "../../android/app/src/main/jniLibs",
        "build",
        "--release",
    )
}

tasks.named("preBuild").configure {
    dependsOn(buildRustCore)
}
