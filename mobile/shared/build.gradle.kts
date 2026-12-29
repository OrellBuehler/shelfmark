import org.openapitools.generator.gradle.plugin.tasks.GenerateTask

plugins {
    alias(libs.plugins.kotlinMultiplatform)
    alias(libs.plugins.androidLibrary)
    alias(libs.plugins.kotlinSerialization)
    alias(libs.plugins.sqldelight)
    alias(libs.plugins.skie)
    alias(libs.plugins.openapi)
}

val generateClient =
    tasks.register<GenerateTask>("generateClient") {
        generatorName = "kotlin"
        library = "multiplatform"
        inputSpec = rootDir.resolve("../docs/openapi.json")
        outputDir = layout.buildDirectory.dir("openapi")
        packageName = "app.shelfmark.api"
        cleanupOutput = true
        configOptions = mapOf("dateLibrary" to "string", "nonPublicApi" to "true", "enumUnknownDefaultCase" to "true")
        globalProperties = listOf("modelDocs", "modelTests", "apiDocs", "apiTests").associateWith { "false" }
        nameMappings = mapOf("size" to "size")
        typeMappings = mapOf("AnyType" to "JsonElement")
        importMappings = mapOf("JsonElement" to "kotlinx.serialization.json.JsonElement")
    }

tasks.named { it == "prepareAndroidMainArtProfile" }.configureEach { dependsOn(generateClient) }

kotlin {
    android {
        namespace = "app.shelfmark.shared"
        compileSdk {
            version =
                release(37) {
                    minorApiLevel = 1
                }
        }
        minSdk = 26
        withHostTest {}
    }

    listOf(iosArm64(), iosSimulatorArm64(), watchosArm64(), watchosDeviceArm64(), watchosSimulatorArm64()).forEach {
        it.binaries.framework {
            baseName = "Shared"
            isStatic = true
        }
    }

    sourceSets {
        commonMain {
            kotlin.srcDir(generateClient.map { it.outputDir.dir("src/commonMain/kotlin") })
        }
        commonMain.dependencies {
            implementation(libs.kotlinx.coroutines.core)
            implementation(libs.kotlinx.serialization.json)
            implementation(libs.kotlinx.io.core)
            implementation(libs.ktor.client.core)
            implementation(libs.ktor.client.content)
            implementation(libs.ktor.json)
        }
        androidMain.dependencies {
            implementation(libs.ktor.client.okhttp)
            implementation(libs.sqldelight.android)
        }
        appleMain.dependencies {
            implementation(libs.ktor.client.darwin)
            implementation(libs.sqldelight.native)
        }
        commonTest.dependencies {
            implementation(libs.kotlin.test)
            implementation(libs.kotlinx.coroutines.test)
        }
        getByName("androidHostTest").dependencies {
            implementation(libs.ktor.client.mock)
            implementation(libs.sqldelight.jvm)
        }
    }
}

sqldelight {
    databases {
        create("Database") {
            packageName.set("app.shelfmark.library.db")
        }
    }
}

skie {
    analytics {
        enabled.set(false)
    }
}
