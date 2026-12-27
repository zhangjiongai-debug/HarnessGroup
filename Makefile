.PHONY: all proto control worker app test e2e clean

all: proto control worker app

proto:
	rm -rf gen/go/harness gen/rust/src/pb gen/ts/src gen/swift/Sources/HarnessProto gen/kotlin/src gen/csharp/Generated
	buf lint
	buf generate

control:
	mkdir -p bin
	rm -f bin/harness-control
	@BASE_VER="$$(tr -d '[:space:]' < control-plane/VERSION)"; \
	BUILD_NUM="$$(git rev-list --count HEAD 2>/dev/null || echo 0)"; \
	SHORT_SHA="$$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"; \
	APP_VERSION="$$(bash scripts/component-version.sh control "$$BASE_VER" 2>/dev/null || echo "$$BASE_VER")"; \
	cd control-plane && go build \
		-ldflags="-X github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater.Version=$${APP_VERSION} -X github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater.Build=$${BUILD_NUM} -X github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater.Commit=$${SHORT_SHA}" \
		-o ../bin/harness-control ./cmd/harness-control

worker:
	cd worker && cargo build --release -p harnessd
	mkdir -p bin
	rm -f bin/harnessd
	cp worker/target/release/harnessd bin/harnessd

app:
	./clients/apple/scripts/build_macos_app.sh

test:
	cd control-plane && go test ./...
	cd worker && cargo test --workspace
	./clients/apple/scripts/run_tests.sh

e2e: control worker
	python3 scripts/e2e_verify.py
	python3 -B scripts/e2e_recovery.py

clean:
	rm -rf bin dist control-plane/bin worker/target clients/apple/.build clients/apple/dist
