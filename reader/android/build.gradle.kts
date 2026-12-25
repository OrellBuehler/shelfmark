plugins {
    id("com.android.library") version "9.5.3"
    id("org.jlleitschuh.gradle.ktlint") version "15.0.1"
}

group = "app.shelfmark"

val rust = layout.buildDirectory.dir("rust")

android {
    namespace = "app.shelfmark.epub"
    compileSdk {
        version =
            release(37) {
                minorApiLevel = 1
            }
    }

    defaultConfig {
        minSdk = 26
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            jniLibs.directories.add("build/rust/jniLibs")
            kotlin.directories.add("build/rust/kotlin")
        }
        getByName("androidTest").assets.directories.add("../sample")
    }
}

dependencies {
    api("net.java.dev.jna:jna:5.19.1@aar")
    implementation("androidx.annotation:annotation:1.11.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test:core:1.7.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
}

ktlint {
    version.set("1.5.0")
    android.set(true)
    filter {
        exclude { it.file.path.contains("/build/") }
    }
}

val buildRust =
    tasks.register<Exec>("buildRust") {
        commandLine("./build.sh")
    }

tasks.named("preBuild") { dependsOn(buildRust) }
