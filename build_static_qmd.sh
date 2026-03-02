#!/bin/bash
# build_static_qmd.sh - 编译 qmd (含 sqlite-vec 静态链接)

set -e

echo "=== 编译 qmd (含 sqlite-vec) ==="
echo ""

# 1. 设置环境变量
# 解决 GCC 9.4.0 memcmp bug (https://gcc.gnu.org/bugzilla/show_bug.cgi?id=95189)
export CFLAGS="-fno-builtin-memcmp"

echo "环境变量已设置:"
echo "  CFLAGS: $CFLAGS"
echo ""

# 2. 进入项目目录
cd "$(dirname "$0")"
echo "项目目录：$(pwd)"
echo ""

# 3. 编译
echo "开始编译 (这可能需要 2-5 分钟)..."
cargo build --release

# 4. 验证
echo ""
echo "=== 编译完成 ==="
BINARY="target/release/qmd"
echo "二进制文件：$BINARY"
ls -lh "$BINARY"
echo ""
echo "文件类型:"
file "$BINARY"
echo ""

# 5. 运行测试
echo "=== 运行测试 ==="
$BINARY test
