import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
}

val repoDir: File = rootProject.projectDir.resolve("../..").canonicalFile
val pageSource: File = repoDir.resolve("web")
val coreAbis: List<String> =
    providers.gradleProperty("orbit.abis").getOrElse("arm64-v8a,x86_64").split(',').map { it.trim() }.filter { it.isNotEmpty() }
val buildPage: Boolean = providers.gradleProperty("orbit.buildPage").getOrElse("true").toBoolean()
val releaseStoreFile: String? = providers.environmentVariable("ORBIT_RELEASE_STORE_FILE").orNull

android {
    namespace = "io.drypeng.orbit"
    compileSdk = 37
    ndkVersion = libs.versions.ndk.get()

    defaultConfig {
        applicationId = "io.drypeng.orbit"
        minSdk = 28
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
        ndk {
            abiFilters += coreAbis
        }
    }

    signingConfigs {
        if (releaseStoreFile != null) {
            create("release") {
                storeFile = file(releaseStoreFile)
                storePassword = providers.environmentVariable("ORBIT_RELEASE_STORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("ORBIT_RELEASE_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("ORBIT_RELEASE_KEY_PASSWORD").get()
            }
        }
    }

    buildTypes {
        release {
            if (releaseStoreFile != null) {
                signingConfig = signingConfigs.getByName("release")
            }
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    buildFeatures {
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

dependencies {
    implementation(libs.androidx.activity)
    implementation(libs.androidx.core)
    implementation(libs.androidx.webkit)
}

abstract class BuildPage @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Internal
    abstract val webDir: DirectoryProperty

    @TaskAction
    fun run() {
        val dir = webDir.get().asFile
        exec.exec {
            workingDir = dir
            commandLine("npm", "ci")
        }
        exec.exec {
            workingDir = dir
            commandLine("npm", "run", "build:local")
        }
    }
}

abstract class BuildCore @Inject constructor(
    private val exec: ExecOperations,
    private val files: FileSystemOperations,
) : DefaultTask() {
    @get:Internal
    abstract val crateDir: DirectoryProperty

    @get:Internal
    abstract val pageDir: DirectoryProperty

    @get:Internal
    abstract val targetDir: DirectoryProperty

    @get:Internal
    abstract val stagingDir: DirectoryProperty

    @get:Internal
    abstract val ndkDir: DirectoryProperty

    @get:Input
    abstract val abis: ListProperty<String>

    @get:Input
    abstract val minSdk: Property<Int>

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun run() {
        val staging = stagingDir.get().asFile
        files.delete { delete(staging) }
        exec.exec {
            workingDir = crateDir.get().asFile
            environment("ANDROID_NDK_HOME", ndkDir.get().asFile.absolutePath)
            environment("CARGO_TARGET_DIR", targetDir.get().asFile.absolutePath)
            environment("ORBIT_UI_DIST", pageDir.get().asFile.absolutePath)
            val args = mutableListOf("cargo", "ndk")
            abis.get().forEach { args += listOf("-t", it) }
            args += listOf("-P", minSdk.get().toString(), "-o", staging.absolutePath, "build", "--release", "--locked")
            commandLine(args)
        }
        files.sync {
            from(staging)
            include("*/liborbit.so")
            into(outputDir)
        }
    }
}

val buildPageTask = tasks.register<BuildPage>("buildPage") {
    group = "build"
    webDir.set(pageSource)
    enabled = buildPage
}

androidComponents {
    onVariants { variant ->
        val suffix = variant.name.replaceFirstChar { it.uppercase() }
        val core = tasks.register<BuildCore>("buildCore$suffix") {
            group = "build"
            dependsOn(buildPageTask)
            crateDir.set(rootProject.layout.projectDirectory.dir("corejni"))
            pageDir.set(pageSource.resolve("dist-local"))
            targetDir.set(rootProject.layout.projectDirectory.dir(".build/target"))
            stagingDir.set(layout.buildDirectory.dir("intermediates/orbit-core/$suffix"))
            ndkDir.set(androidComponents.sdkComponents.ndkDirectory)
            abis.set(coreAbis)
            minSdk.set(28)
            outputs.upToDateWhen { false }
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(core, BuildCore::outputDir)
    }
}
