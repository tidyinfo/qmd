#!/bin/bash
# QMD Business Integration Test Runner

set -e

BINARY="./target/x86_64-unknown-linux-gnu/release/qmd-business-test"
DOCS_DIR="/tmp/qmd_test_data"

echo "=========================================="
echo "  QMD 业务集成测试"
echo "=========================================="
echo ""

# 确保测试数据存在
if [ ! -d "$DOCS_DIR" ]; then
    echo "创建测试数据..."
    mkdir -p "$DOCS_DIR/notes" "$DOCS_DIR/docs"
    
    cat > "$DOCS_DIR/docs/rust_install.md" << 'DOCEOF'
# Rust 安装指南
使用 rustup 安装 Rust 编译器。运行 'cargo build' 进行编译。
DOCEOF
    
    cat > "$DOCS_DIR/notes/meeting_0301.md" << 'DOCEOF'
# 团队周会
我们讨论了如何提高系统性能和内存安全。张三建议切换到系统底层语言以获得更好的控制。
DOCEOF
    
    cat > "$DOCS_DIR/notes/recipe.md" << 'DOCEOF'
# 菜谱
今天晚上吃红烧肉，需要准备五花肉和冰糖。
DOCEOF
    
    echo "✓ 测试数据创建完成"
    echo ""
fi

# 运行测试
echo "运行业务集成测试..."
echo ""
$BINARY

echo ""
echo "=========================================="
echo "  测试完成"
echo "=========================================="
