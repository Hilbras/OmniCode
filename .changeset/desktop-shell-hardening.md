---
"@hilbras/omnicode-desktop": patch
---

Harden the Electron shell: disable the RunAsNode, inspector, and NODE_OPTIONS fuses, serve a Content-Security-Policy on `app://` responses, constrain provider fetches to loopback HTTP, deny permissions by default, require TLS for non-loopback update feeds, and redact renderer log text.
