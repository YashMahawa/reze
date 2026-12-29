plugins { id("com.android.application"); id("org.jetbrains.kotlin.plugin.compose"); id("com.chaquo.python") }
android {
    namespace = "dev.agichaos.reze"
    compileSdk { version = release(37) }
    defaultConfig { applicationId = "dev.agichaos.reze"; minSdk = 26; targetSdk = 36; versionCode = 1068; versionName = "1.0.2"; ndk { abiFilters += (System.getenv("REZE_ABIS") ?: "arm64-v8a").split(',') }; testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"; buildConfigField("String", "UPDATE_KEY", "\"${rootProject.file("../packaging/keys/update-signing.pub").readText().trim()}\"") }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    signingConfigs {
        create("distribution") {
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
            val path = System.getenv("REZE_KEYSTORE")
            if (path != null) { storeFile = file(path); storePassword = System.getenv("REZE_STORE_PASSWORD"); keyAlias = System.getenv("REZE_KEY_ALIAS"); keyPassword = System.getenv("REZE_KEY_PASSWORD") }
        }
    }
    buildTypes {
        release { isMinifyEnabled = true; isShrinkResources = true; proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro"); signingConfig = if (System.getenv("REZE_KEYSTORE") != null) signingConfigs.getByName("distribution") else null }
    }
    // Compress native libraries for the normal download. Keep aligned ELF files;
    // Android extracts them at installation, rather than inflating APK size.
    packaging { jniLibs { useLegacyPackaging = true }; resources { excludes += listOf("/META-INF/{AL2.0,LGPL2.1}", "/META-INF/versions/9/OSGI-INF/MANIFEST.MF") } }
    lint { error += "ObsoleteSdkInt" }
    testOptions {
        unitTests.isIncludeAndroidResources = true
        // The portable-note tests build 30 MB+ files; Gradle's 512 MB default runs out.
        unitTests.all {
            it.maxHeapSize = "2g"
            // The shared Rust core built for this computer (scripts/build-android.sh).
            System.getenv("REZE_HOST_CORE")?.let { core -> it.inputs.file(core); it.systemProperty("reze.core.path", core) }
        }
    }
}
kotlin { jvmToolchain(17) }
chaquopy { defaultConfig { version = System.getenv("REZE_PYTHON") ?: "3.13"; System.getenv("REZE_BUILD_PYTHON")?.let { buildPython(it) } } }
dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    implementation("com.google.zxing:core:3.5.3")
    implementation("androidx.core:core-ktx:1.16.0")
    implementation(platform("androidx.compose:compose-bom:2025.09.00"))
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.material3:material3:1.5.0-alpha29")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.3")
    implementation("androidx.documentfile:documentfile:1.1.0")
    implementation("com.caverock:androidsvg-aar:1.4")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    // Ed25519 for the signed release checksums: Android has none before API 33.
    implementation("org.bouncycastle:bcprov-jdk18on:1.78.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.14.1")
    testImplementation(platform("androidx.compose:compose-bom:2025.09.00"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation(platform("androidx.compose:compose-bom:2025.09.00"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
