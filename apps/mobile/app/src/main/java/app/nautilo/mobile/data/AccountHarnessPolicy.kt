package app.nautilo.mobile.data

/** The unified Google account can run only in the native Antigravity harness. */
internal fun accountSelectable(harness: String, kind: String, accountHarness: String): Boolean =
    if (harness == "antigravity" || accountHarness == "antigravity")
        harness == "antigravity" && kind == "login" && accountHarness == "antigravity"
    else true
