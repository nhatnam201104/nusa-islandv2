# Nusa Island: cài cục bộ cho người dùng hiện tại (quyết định 5). Không cần sudo.
#
#   make build      binary release + kiểm schema
#   make install    cài extension + binary, bật extension (đăng nhập lại để nạp)
#   make uninstall  gỡ hẳn: trả đồng hồ, bỏ khỏi enabled-extensions, xoá file, dữ liệu, cài đặt
#   make backup     sao lưu cài đặt + dữ liệu ra $(BACKUP)
#   make restore    khôi phục từ BACKUP=<file>
#   make test       cargo + unit JS/Python + kịch bản headless + kịch bản cài đặt trong sandbox
#   make perf       đo trên phiên thật (notch đã cài và đang chạy), ~10 phút, xem docs/perf-baseline.md

SHELL := /bin/bash
.SHELLFLAGS := -euo pipefail -c
BACKUP ?= $(HOME)/nusa-island-backup-$(shell date +%Y%m%d-%H%M%S).tar.gz

.PHONY: build install uninstall backup restore test test-rust test-js test-tools test-headless test-install perf

build:
	cargo build --release --locked -p nusa-island
	glib-compile-schemas --strict --dry-run extension/schemas

install: build
	tools/install/install.sh "$(CURDIR)"

uninstall:
	tools/install/uninstall.sh

backup:
	tools/install/backup.sh "$(BACKUP)"

restore:
	@test -n "$(filter-out $(HOME)/nusa-island-backup-%,$(BACKUP))" || { echo "usage: make restore BACKUP=<file>" >&2; exit 2; }
	tools/install/restore.sh "$(BACKUP)"

test: test-rust test-js test-tools test-headless test-install

test-rust:
	cargo test --locked
	cargo clippy --locked --all-targets -- -D warnings

test-js:
	node --test tests/unit

test-tools:
	python3 -m unittest discover -s tests/tools

test-headless:
	tests/headless/run.sh

test-install: build
	tests/install/run.sh

perf:
	tools/perf/baseline.py all
