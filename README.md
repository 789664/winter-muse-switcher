# winter-muse-switcher (validation build)

Muse-only desktop account switcher + quota display. Design: DESIGN.md.
Derived in part from ldjx7/multi-agent-account-manager (Apache-2.0), see NOTICE.

## Real-device checks still required (YU)
1. Google login inside embedded WebView (blocked or not) - day-one check.
2. includeAgreement=false quota response; if empty, report before changing.
3. Two low-value accounts: switch x3 no cross-login, restart keeps login,
   quota matches muse.ai web, delete account then re-add requires login.
4. Popup OAuth: v1 denies popups; note any login flow that needs one.
Unsigned CI artifacts only; use low-value backup accounts, never main/P0.
