```
android2smali/
├── Cargo.toml
├── Cargo.lock
├── README.md
├── AGENTS.md
├── .gitignore
├── src/
│   ├── main.rs
│   ├── cli/
│   │   └── mod.rs
│   ├── core/
│   │   ├── mod.rs
│   │   ├── pipeline.rs
│   │   ├── workspace.rs
│   │   ├── config.rs
│   │   └── error.rs
│   ├── toolchain/
│   │   ├── mod.rs
│   │   ├── process.rs
│   │   ├── kotlin.rs
│   │   ├── java.rs
│   │   ├── d8.rs
│   │   ├── smali.rs
│   │   ├── baksmali.rs
│   │   └── apktool.rs
│   ├── android/
│   │   ├── mod.rs
│   │   ├── sdk.rs
│   │   └── platform.rs
│   └── output/
│       ├── mod.rs
│       └── writer.rs
├── tests/
│   ├── kotlin_pipeline.rs
│   ├── java_pipeline.rs
│   ├── dex_disassembly.rs
│   ├── smali_assembly.rs
│   ├── apk_decode.rs
│   └── toolchain_detection.rs
└── examples/
    ├── kotlin/
    ├── java/
    └── smali/
```