.PHONY: all proto server control worker app test test-directory e2e clean

all: proto server control worker app

proto:
	rm -rf gen/go/harness gen/rust/src/pb gen/ts/src gen/swift/Sources/HarnessProto gen/kotlin/src gen/csharp/Generated
	buf lint
	buf generate

server:
	mkdir -p bin
	cd server && go build -o ../bin/harness-server .

control:
	mkdir -p bin
	rm -f bin/harness-control
	cd control-plane && go build -o ../bin/harness-control ./cmd/harness-control

worker:
	cd worker && cargo build --release -p harnessd
	mkdir -p bin
	rm -f bin/harnessd
	cp worker/target/release/harnessd bin/harnessd

app:
	./clients/apple/scripts/build_macos_app.sh

test:
	cd server && go test ./...
	cd control-plane && go test ./...
	cd worker && cargo test --workspace
	./clients/apple/scripts/run_tests.sh

test-directory:
	cd server && go test -count=1 -tags desktopintegration -run '^TestDirectoryDesktop$$' -v

e2e: server control worker
	python3 scripts/e2e_verify.py
	python3 -B scripts/e2e_recovery.py

clean:
	rm -rf bin dist control-plane/bin worker/target clients/apple/.build clients/apple/dist
