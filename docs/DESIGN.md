# Interface and motion

OneConnect uses charcoal (`#101416`, `#1C2325`), mint (`#5FE0CD`) and lime (`#CEF780`), with corresponding accessible light-theme colors. Desktop bundles Manrope locally; Android uses native Compose typography. The linked-loop mark and device illustrations use vector/CSS drawing, keeping assets compact and crisp at different display scales.

Both apps prioritize a device's current state, a clear destination and a direct action. Desktop uses Devices, Transfers, Clipboard, Inbox, Photos and Settings. Android uses four compact navigation destinations and the system share/document picker. Empty states explain the next step; unavailable features are labelled as in development. No fabricated devices, transfers or connection health appear in the product.

Motion includes floating phone/computer artwork, discovery rings, card feedback, page entrance transitions, modal entrance, progress movement and status feedback. Desktop's basic interaction transition is 180 ms and page entrance is 320 ms. Decorative artwork and discovery rings settle after a short introduction; continuous spinners indicate actual work. Hidden desktop windows pause CSS animations and remove UI polling timers. Native connections and file dispatch continue independently. Android uses spring feedback and page transitions, with its animation preference. System reduced-motion settings disable motion; high-contrast/focus states remain readable.

Every animation should help locate an action, explain discovery or acknowledge progress. Keep most effects to transforms and opacity, avoid large video/canvas backgrounds, pause inactive work, and measure frame timing on reference hardware. A consumer release needs keyboard, screen-reader, contrast, zoom and low-end Android review in addition to visual inspection.

Product copy uses concrete words: **Pair a device**, **Send clipboard**, **Forget device**, **Disconnect** and **Try again**. Explain what is happening and what the user can do. No AI slogans, fabricated performance numbers or promotional jargon. Technical protocol details belong in documentation rather than everyday action labels.
