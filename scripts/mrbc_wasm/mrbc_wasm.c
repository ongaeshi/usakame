#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

#include "mrc_common.h"
#include "mrc_ccontext.h"
#include "mrc_compile.h"
#include "mrc_dump.h"
#include "mrc_irep.h"

/* Defined in vendor/mruby-compiler2/src/ccontext.c (not declared in mrc_ccontext.h) */
extern const char *mrc_ccontext_error_message(mrc_ccontext *c);
extern uint32_t mrc_ccontext_error_line(mrc_ccontext *c);
extern uint32_t mrc_ccontext_error_column(mrc_ccontext *c);

#ifdef __EMSCRIPTEN__
#include <emscripten/emscripten.h>
#define WASM_EXPORT(name) EMSCRIPTEN_KEEPALIVE
#else
#define WASM_EXPORT(name) __attribute__((export_name(name)))
#endif

static uint8_t *g_result_buf = NULL;
static size_t g_result_len = 0;

static char g_error_buf[4096];
static size_t g_error_len = 0;

static void clear_state(void) {
  if (g_result_buf != NULL) {
    free(g_result_buf);
    g_result_buf = NULL;
  }
  g_result_len = 0;
  g_error_buf[0] = '\0';
  g_error_len = 0;
}

static void set_error(const char *msg) {
  if (msg == NULL) {
    g_error_buf[0] = '\0';
    g_error_len = 0;
    return;
  }
  size_t n = strlen(msg);
  if (n >= sizeof(g_error_buf)) {
    n = sizeof(g_error_buf) - 1;
  }
  memcpy(g_error_buf, msg, n);
  g_error_buf[n] = '\0';
  g_error_len = n;
}

WASM_EXPORT("mrbc_alloc")
void *mrbc_alloc(size_t size) {
  return malloc(size > 0 ? size : 1);
}

WASM_EXPORT("mrbc_free")
void mrbc_free(void *ptr) {
  if (ptr != NULL) {
    free(ptr);
  }
}

WASM_EXPORT("mrbc_free_result")
void mrbc_free_result(void) {
  clear_state();
}

WASM_EXPORT("mrbc_result_ptr")
const uint8_t *mrbc_result_ptr(void) {
  return g_result_buf;
}

WASM_EXPORT("mrbc_result_len")
size_t mrbc_result_len(void) {
  return g_result_len;
}

WASM_EXPORT("mrbc_error_ptr")
const char *mrbc_error_ptr(void) {
  return g_error_buf;
}

WASM_EXPORT("mrbc_error_len")
size_t mrbc_error_len(void) {
  return g_error_len;
}

/*
 * Compile UTF-8 Ruby source code into mruby bytecode (.mrb).
 * Returns 0 on success (bytecode available via mrbc_result_ptr/len),
 * or non-zero on error (message available via mrbc_error_ptr/len).
 */
WASM_EXPORT("mrbc_compile")
int mrbc_compile(const uint8_t *src, size_t src_len, const char *filename) {
  clear_state();

  if (src == NULL) {
    set_error("Source pointer is null");
    return 1;
  }

  /* Ensure NUL-terminated copy because mrc_load_string_cxt / Prism expects it */
  uint8_t *code_copy = (uint8_t *)malloc(src_len + 1);
  if (code_copy == NULL) {
    set_error("Out of memory while copying source code");
    return 2;
  }
  if (src_len > 0) {
    memcpy(code_copy, src, src_len);
  }
  code_copy[src_len] = '\0';

  mrc_ccontext *c = mrc_ccontext_new(NULL);
  if (c == NULL) {
    free(code_copy);
    set_error("Failed to create mruby-compiler2 context");
    return 3;
  }

  const char *fname = (filename != NULL && filename[0] != '\0') ? filename : "game.rb";
  mrc_ccontext_filename(c, fname);

  const uint8_t *src_ptr = code_copy;
  mrc_irep *irep = mrc_load_string_cxt(c, &src_ptr, src_len);

  if (irep == NULL) {
    const char *err_msg = mrc_ccontext_error_message(c);
    uint32_t line = mrc_ccontext_error_line(c);
    uint32_t col = mrc_ccontext_error_column(c);
    if (err_msg != NULL && err_msg[0] != '\0') {
      int written = snprintf(
        g_error_buf,
        sizeof(g_error_buf),
        "%s:%u:%u: %s",
        fname,
        (unsigned)line,
        (unsigned)col,
        err_msg
      );
      if (written < 0) {
        set_error(err_msg);
      } else if ((size_t)written >= sizeof(g_error_buf)) {
        g_error_len = sizeof(g_error_buf) - 1;
        g_error_buf[g_error_len] = '\0';
      } else {
        g_error_len = (size_t)written;
      }
    } else {
      set_error("SyntaxError: Failed to compile Ruby code");
    }
    mrc_ccontext_free(c);
    free(code_copy);
    return 4;
  }

  uint8_t *bin = NULL;
  size_t bin_size = 0;
  int dump_rc = mrc_dump_irep(c, irep, MRC_DUMP_DEBUG_INFO, &bin, &bin_size);
  mrc_irep_free(c, irep);
  mrc_ccontext_free(c);
  free(code_copy);

  if (dump_rc != MRC_DUMP_OK || bin == NULL || bin_size == 0) {
    if (bin != NULL) {
      free(bin);
    }
    set_error("Failed to dump compiled mruby bytecode");
    return 5;
  }

  g_result_buf = bin;
  g_result_len = bin_size;
  return 0;
}
