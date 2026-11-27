import { useEffect, useState } from 'react';
import { initWasm } from '../wasm';

let ready = false;

/** True once the main-thread wasm module is initialised. */
export function useWasmReady(): boolean {
  const [ok, setOk] = useState(ready);
  useEffect(() => {
    if (ready) return;
    let live = true;
    void initWasm().then(() => {
      ready = true;
      if (live) setOk(true);
    });
    return () => {
      live = false;
    };
  }, []);
  return ok;
}
