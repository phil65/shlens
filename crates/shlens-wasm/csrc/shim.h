/* Force-included when compiling tree-sitter-bash for wasm32-unknown-unknown: its scanner
   uses isdigit without including <ctype.h>, and tree-sitter's minimal wasm libc headers
   (tree-sitter-language/wasm/include) don't declare it. */
#ifndef SHLENS_WASM_SHIM_H_
#define SHLENS_WASM_SHIM_H_
static inline int isdigit(int c) { return c >= '0' && c <= '9'; }
#endif
