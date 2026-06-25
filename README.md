# credox-gateway (High-Performance Axum Permissive Proxy)

The central edge server of the CredoX ecosystem, acting as a low-latency data router and visual component generator.

### Key Features:
* **Permissive CORS Architecture**: Fully unblocks secure WebAssembly (WASM) cross-origin resource requests.
* **Two-Way Ledger Exploration**: Queries backend tables symmetrically using SeaORM `Condition::any()` handlers to parse both sender and receiver chains.
* **Cyberpunk Terminal UI Compiler**: Statically builds high-contrast, color-coded HTML components (Green: Safe, Amber: Warning, Red: Critical Risk) mapped to score intervals directly inside the backend layer to accelerate client rendering.
