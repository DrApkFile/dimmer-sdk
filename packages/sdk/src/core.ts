/**
 * The Raspel-backed checker, compiled to WebAssembly with no imports. It is
 * instantiated once, lazily, and every call is a JSON request and response.
 * The response is parsed as unknown and validated by the caller's schema.
 */
import { CORE_BASE64, CORE_SHA256 } from "./wasm.js";
import { DimmerError } from "./errors.js";

interface CoreExports {
  memory: WebAssembly.Memory;
  dimmer_alloc(len: number): number;
  dimmer_free(ptr: number, len: number): void;
  dimmer_check(ptr: number, len: number): bigint;
}

let instance: Promise<CoreExports> | null = null;

function decodeBase64(text: string): Uint8Array {
  if (typeof atob === "function") {
    const raw = atob(text);
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out;
  }
  throw new DimmerError("core_unavailable", "no base64 decoder");
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await globalThis.crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function isCore(value: unknown): value is CoreExports {
  if (typeof value !== "object" || value === null) return false;
  const v = value as Record<string, unknown>;
  return (
    v.memory instanceof WebAssembly.Memory &&
    typeof v.dimmer_alloc === "function" &&
    typeof v.dimmer_free === "function" &&
    typeof v.dimmer_check === "function"
  );
}

async function load(): Promise<CoreExports> {
  const bytes = decodeBase64(CORE_BASE64);
  if ((await sha256Hex(bytes)) !== CORE_SHA256) throw new DimmerError("core_unavailable", "checker bytes do not match their hash");
  const { instance: made } = await WebAssembly.instantiate(bytes as BufferSource, {});
  if (!isCore(made.exports)) throw new DimmerError("core_unavailable", "unexpected checker exports");
  return made.exports;
}

/** Load the checker now instead of on the first check. */
export function warmUp(): Promise<void> {
  return core().then(() => undefined);
}

function core(): Promise<CoreExports> {
  if (!instance) {
    instance = load().catch((e: unknown) => {
      instance = null;
      throw e instanceof DimmerError ? e : new DimmerError("core_unavailable", String(e));
    });
  }
  return instance;
}

/** One request to the checker. Calls are synchronous inside the module. */
export async function callCore(request: unknown): Promise<unknown> {
  const exports = await core();
  const input = new TextEncoder().encode(JSON.stringify(request));
  const ptr = exports.dimmer_alloc(input.length);
  if (ptr === 0) throw new DimmerError("core_unavailable", "out of memory");
  let packed: bigint;
  try {
    new Uint8Array(exports.memory.buffer, ptr, input.length).set(input);
    packed = exports.dimmer_check(ptr, input.length);
  } finally {
    exports.dimmer_free(ptr, input.length);
  }
  const outPtr = Number(packed >> 32n);
  const outLen = Number(packed & 0xffffffffn);
  const text = new TextDecoder().decode(new Uint8Array(exports.memory.buffer, outPtr, outLen));
  exports.dimmer_free(outPtr, outLen);
  return JSON.parse(text) as unknown;
}
