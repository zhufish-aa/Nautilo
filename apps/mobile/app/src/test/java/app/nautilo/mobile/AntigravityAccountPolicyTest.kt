package app.nautilo.mobile

import app.nautilo.mobile.data.accountSelectable
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AntigravityAccountPolicyTest {
    @Test fun accountIsNativeOnlyWithoutChangingOtherRouting() {
        assertTrue(accountSelectable("antigravity", "login", "antigravity"))
        assertFalse(accountSelectable("codex", "login", "antigravity"))
        assertFalse(accountSelectable("", "login", "antigravity"))
        assertFalse(accountSelectable("antigravity", "api", ""))
        assertFalse(accountSelectable("antigravity", "login", "opencode"))
        assertTrue(accountSelectable("codex", "login", "opencode"))
    }
}
