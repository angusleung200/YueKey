BUILD_DIR ?= build
CARGO_TARGET_DIR ?= target
BIN := $(CARGO_TARGET_DIR)/release
XTASK := $(BIN)/xtask
.DEFAULT_GOAL := all
.PHONY: all fetch data native prediction test packages speech rust tools clean

all: prediction rust
tools:
	cargo build --locked --release -p xtask
fetch: tools
	$(XTASK) fetch
data: fetch
	$(XTASK) data
	$(XTASK) check-data
native:
	cmake -S . -B $(BUILD_DIR)/native -DCMAKE_BUILD_TYPE=Release
	cmake --build $(BUILD_DIR)/native --parallel 2
prediction: data native
	$(BUILD_DIR)/native/quick-hk-build-predict $(BUILD_DIR)/data/quick_hk.predict.db < $(BUILD_DIR)/data/quick_hk.predict.tsv
rust:
	cargo build --release --locked -p yuekey-cli -p yuekey-speech
speech: rust tools
	$(XTASK) speech
test: all speech
	cargo fmt --all --check
	cargo test --release --locked --workspace
	cargo test --release --locked -p xtask --test engine -- --ignored
	YUEKEY_RUNTIME_DIR="$(CURDIR)/build/linux-dist/yuekey-speech" cargo test --release --locked -p yuekey-speech --test native -- --ignored
	cargo build --release --locked --examples -p yuekey-linux -p yuekey-ui
	ctest --test-dir $(BUILD_DIR)/native --output-on-failure
	QUICK_HK_ISOLATED_BUS=1 dbus-run-session -- $(BIN)/examples/smoke_dictation_bridge
	xvfb-run -a $(BIN)/examples/check_ui build/ui
	SLINT_SCALE_FACTOR=2 xvfb-run -a -s "-screen 0 2400x1800x24" $(BIN)/examples/check_ui build/ui-2x
packages: all speech
	$(XTASK) deb
clean:
	cmake -E rm -rf $(BUILD_DIR)/native
