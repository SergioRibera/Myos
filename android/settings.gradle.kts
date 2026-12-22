pluginManagement {
    // istmo's sources at the revision Cargo.lock pins (`[patch.crates-io]`
    // in Cargo.toml): the Gradle plugin and the Kotlin runtime must match
    // the Rust crates, and that revision is newer than the published
    // artifacts. `cargo metadata` fetches the checkout and names its path,
    // so nothing here depends on where Cargo keeps it.
    val istmoRoot: File = run {
        val cargo = System.getenv("CARGO") ?: "cargo"
        val metadata = providers.exec {
            workingDir = rootDir.parentFile
            commandLine(cargo, "metadata", "--format-version", "1", "--locked")
        }.standardOutput.asText.get()
        val packages = (groovy.json.JsonSlurper().parseText(metadata) as Map<*, *>)["packages"] as List<*>
        val core = packages
            .map { it as Map<*, *> }
            .firstOrNull { it["name"] == "istmo-core" }
            ?: throw GradleException("istmo-core is not in the cargo dependency graph")
        // <root>/crates/core/Cargo.toml
        File(core["manifest_path"] as String).parentFile.parentFile.parentFile
    }
    gradle.extensions.extraProperties["istmoRoot"] = istmoRoot.path
    includeBuild(File(istmoRoot, "runtime/gradle-plugin"))

    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "myos"
include(":app")
