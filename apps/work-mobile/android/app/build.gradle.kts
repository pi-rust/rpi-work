import groovy.json.JsonOutput
import groovy.json.JsonSlurper

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

val downloadConfig = rootProject.layout.projectDirectory.file("../../../config/downloads.json")
val downloadDefaults = JsonSlurper().parseText(providers.fileContents(downloadConfig).asText.get()) as Map<*, *>

// Opt in explicitly. Only the Firebase Android client configuration is public.
val fcm = providers.environmentVariable("RPI_WORK_FCM").orNull == "1"

android {
    val pushSource = if (fcm) "src/fcm" else "src/noFcm"
    sourceSets.getByName("main").kotlin.srcDir("$pushSource/kotlin")
    if (fcm) {
        sourceSets.getByName("main").res.srcDir("$pushSource/res")
        buildFeatures.resValues = true
    }
    buildFeatures.buildConfig = true
    namespace = "com.pirust.rpiwork"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "com.pirust.rpiwork.mobile"
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName

        manifestPlaceholders["remotePushEnabled"] = fcm.toString()
        if (fcm) {
            fun clientValue(key: String, pattern: String): String {
                val value = providers.environmentVariable(key).orNull
                require(value != null && value.matches(Regex(pattern))) { "Missing or invalid $key" }
                return value
            }
            val sender = clientValue("RPI_WORK_FCM_SENDER_ID", "[0-9]{1,20}")
            resValue("string", "gcm_defaultSenderId", sender)
            resValue("string", "google_app_id", clientValue("RPI_WORK_FCM_APP_ID", "1:$sender:android:[a-f0-9]+"))
            resValue("string", "google_api_key", clientValue("RPI_WORK_FCM_API_KEY", "A[A-Za-z0-9_-]{38}"))
            resValue("string", "project_id", clientValue("RPI_WORK_FCM_PROJECT_ID", "[a-z][a-z0-9-]{4,28}[a-z0-9]"))
        }

        for (key in listOf(
            "RPI_WORK_UPDATE_METADATA_URL",
            "RPI_WORK_UPDATE_RELEASES_URL",
            "RPI_WORK_ANDROID_ASSET_REDIRECT_HOSTS",
            "RPI_CDN_BASE_URL",
            "RPI_GITHUB_DOWNLOAD_PREFIX",
        )) {
            val overrideValue = providers.environmentVariable(key).filter {
                key == "RPI_WORK_ANDROID_ASSET_REDIRECT_HOSTS" ||
                    key == "RPI_GITHUB_DOWNLOAD_PREFIX" || it.isNotBlank()
            }
            val defaultValue = downloadDefaults[key] as? String
                ?: error("Missing string download default for $key")
            val value = overrideValue.orElse(defaultValue)
            buildConfigField("String", key, JsonOutput.toJson(value.get().trim()))
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

dependencies {
    if (fcm) {
        implementation("com.google.firebase:firebase-messaging:26.0.3")
        // Messaging exposes Task in getToken but declares it as runtime scope.
        implementation("com.google.android.gms:play-services-tasks:18.4.1")
    }
    implementation("com.google.mlkit:common:18.11.0")
    testImplementation("junit:junit:4.13.2")
}

flutter {
    source = "../.."
}
