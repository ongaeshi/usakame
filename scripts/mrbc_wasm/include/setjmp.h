#ifndef USAKAME_WASM_SETJMP_SHIM_H
#define USAKAME_WASM_SETJMP_SHIM_H

/*
 * Minimal setjmp/longjmp shim for wasm32-wasi builds of mruby-compiler2.
 *
 * Syntax errors are reported by Prism before codegen without calling longjmp.
 * If codegen_error() triggers MRC_THROW -> longjmp(), trapping allows the JS
 * host to catch the trap, read captured stderr diagnostics, and re-instantiate
 * the compiler module cleanly.
 */
typedef int jmp_buf[1];

static inline int setjmp(jmp_buf env) {
  (void)env;
  return 0;
}

static inline _Noreturn void longjmp(jmp_buf env, int val) {
  (void)env;
  (void)val;
  __builtin_trap();
}

#endif /* USAKAME_WASM_SETJMP_SHIM_H */
