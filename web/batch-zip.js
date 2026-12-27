// The Studio embeds this script alongside app.js. The 24-file limit and the
// decoded byte cap keep offsets within ZIP32 and bound temporary allocations.
const batchZip = (() => {
  const limit = 64 * 1024 * 1024;
  const extensions = new Map([
    ["image/png", "png"], ["image/jpeg", "jpg"], ["image/webp", "webp"],
  ]);

  function entryName(item, index) {
    const extension = extensions.get(item.mime_type);
    if (!extension) throw new Error("Unknown image type");
    // Server output names are ASCII-only. Preserve the original Unicode stem
    // and use the batch position to avoid collisions even on case-folding disks.
    const stem = item.filename.normalize("NFKC").replace(/\.[^.]*$/u, "")
      .replace(/[^\p{L}\p{M}\p{N}_-]+/gu, "_");
    const label = Array.from(stem).slice(0, 48).join("") || "image";
    const number = String(index + 1).padStart(2, "0");
    return new TextEncoder().encode(`${number}-${label}-pixelpatch.${extension}`);
  }

  function size(items) {
    return items.reduce((sum, item) => {
      if (!item.ok) return sum;
      const encoded = item.image_base64;
      if (typeof encoded !== "string" || !encoded.length || encoded.length % 4) return NaN;
      const padding = encoded.endsWith("==") ? 2 : encoded.endsWith("=") ? 1 : 0;
      const bytes = encoded.length / 4 * 3 - padding;
      return bytes === item.report?.after?.bytes ? sum + bytes : NaN;
    }, 0);
  }

  const crcTable = Uint32Array.from({length: 256}, (_, value) => {
    for (let bit = 0; bit < 8; bit++) {
      value = value & 1 ? (value >>> 1) ^ 0xedb88320 : value >>> 1;
    }
    return value;
  });

  function decode(item) {
    const bytes = new Uint8Array(item.report.after.bytes);
    let crc = 0xffffffff;
    let offset = 0;
    // Keep the intermediate binary string small and split on base64 quanta.
    for (let start = 0; start < item.image_base64.length; start += 65536) {
      const chunk = atob(item.image_base64.slice(start, start + 65536));
      for (let i = 0; i < chunk.length; i++) {
        const byte = chunk.charCodeAt(i);
        bytes[offset++] = byte;
        crc = crcTable[(crc ^ byte) & 255] ^ (crc >>> 8);
      }
    }
    if (offset !== bytes.length) throw new Error("Invalid image length");
    return {bytes, crc: crc ^ 0xffffffff};
  }

  function create(items) {
    const total = size(items);
    if (!(total > 0 && total <= limit) || items.length > 24) throw new Error("Invalid ZIP size");
    const parts = [];
    const directory = [];
    let offset = 0;
    let directorySize = 0;
    items.forEach((item, index) => {
      if (!item.ok) return;
      const name = entryName(item, index);
      const {bytes, crc} = decode(item);
      // Stored ZIP entry, UTF-8 name, fixed DOS date (1980-01-01).
      const local = new DataView(new ArrayBuffer(30 + name.length));
      local.setUint32(0, 0x04034b50, true);
      local.setUint16(4, 20, true);
      local.setUint16(6, 0x0800, true);
      local.setUint16(12, 0x21, true);
      local.setUint32(14, crc, true);
      local.setUint32(18, bytes.length, true);
      local.setUint32(22, bytes.length, true);
      local.setUint16(26, name.length, true);
      new Uint8Array(local.buffer, 30).set(name);

      // The directory repeats the local fields from version through extra length.
      const central = new DataView(new ArrayBuffer(46 + name.length));
      central.setUint32(0, 0x02014b50, true);
      // macOS unzip needs a Unix creator to interpret UTF-8 names correctly.
      // Some extractors restore the mode even under a restrictive umask.
      central.setUint16(4, (3 << 8) | 20, true);
      new Uint8Array(central.buffer, 6, 26).set(new Uint8Array(local.buffer, 4, 26));
      central.setUint32(38, 0o100600 << 16, true);
      central.setUint32(42, offset, true);
      new Uint8Array(central.buffer, 46).set(name);
      parts.push(local, bytes);
      directory.push(central);
      offset += local.byteLength + bytes.length;
      directorySize += central.byteLength;
    });
    const end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, directory.length, true);
    end.setUint16(10, directory.length, true);
    end.setUint32(12, directorySize, true);
    end.setUint32(16, offset, true);
    return new Blob([...parts, ...directory, end], {type: "application/zip"});
  }

  return {limit, size, create};
})();
