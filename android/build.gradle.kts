plugins {
    // 8.9.1: Health Connect (istmo-health, connect-client 1.1.0) needs it
    // with compileSdk 36.
    id("com.android.application") version "8.9.1" apply false
    // 2.2: the UnifiedPush connector (istmo-notifications' push) is built
    // with Kotlin 2.1 metadata, which 1.9 compilers cannot read.
    id("org.jetbrains.kotlin.android") version "2.2.10" apply false
}
