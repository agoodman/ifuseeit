// Single entry point for the generated wasm-bindgen module. Both the main
// thread (stateless helpers) and the data worker initialise it through here.
import init from './pkg/ifu_wasm';

export * from './pkg/ifu_wasm';

let ready: Promise<unknown> | null = null;

export function initWasm(): Promise<unknown> {
  ready ??= init();
  return ready;
}
