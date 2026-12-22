plugins {
    // 8.9.1: Health Connect (istmo-health, connect-client 1.1.0) needs it
    // with compileSdk 36.
    id("com.android.application") version "8.9.1" apply false
    id("org.jetbrains.kotlin.android") version "1.9.24" apply false
}
