// The Studio embeds this script alongside app.js. The 24-file limit and the
// decoded byte cap keep offsets within ZIP32 and bound temporary allocations.
const batchZip = (() => {
  const limit = 64 * 1024 * 1024;
  const encoder = new TextEncoder();
  const extensions = new Map([
    ["image/png", "png"], ["image/jpeg", "jpg"], ["image/webp", "webp"],
  ]);

  function entryName(item, position) {
    const extension = extensions.get(item.mime_type);
    if (!extension) throw new Error("Unknown image type");
    // Server output names are ASCII-only. Preserve the original Unicode stem
    // and use the original selection position across all batches and parts.
    const stem = item.filename.normalize("NFKC").replace(/\.[^.]*$/u, "")
      .replace(/[^\p{L}\p{M}\p{N}_-]+/gu, "_");
    const label = Array.from(stem).slice(0, 48).join("") || "image";
    const number = String(position).padStart(2, "0");
    return encoder.encode(`${number}-${label}-pixelpatch.${extension}`);
  }

  function decodedSize(encoded) {
    if (typeof encoded !== "string" || !encoded.length || encoded.length % 4) return NaN;
    const padding = encoded.endsWith("==") ? 2 : encoded.endsWith("=") ? 1 : 0;
    return encoded.length / 4 * 3 - padding;
  }

  function imageSize(item) {
    const bytes = decodedSize(item.image_base64);
    return bytes === item.report?.after?.bytes ? bytes : NaN;
  }

  // Keep only positions and sizes until a user requests one archive.
  function plan(items) {
    const parts = [];
    const oversized = [];
    let part;
    for (const [index, item] of items.entries()) {
      if (!item.ok) continue;
      const bytes = imageSize(item);
      if (!bytes) return {parts: [], oversized, invalid: true};
      if (bytes > limit) {
        oversized.push(index);
        continue;
      }
      if (!part || part.bytes + bytes > limit) {
        part = {indices: [], bytes: 0};
        parts.push(part);
      }
      part.indices.push(index);
      part.bytes += bytes;
    }
    return {parts, oversized};
  }

  const crcTable = Uint32Array.from({length: 256}, (_, value) => {
    for (let bit = 0; bit < 8; bit++) {
      value = value & 1 ? (value >>> 1) ^ 0xedb88320 : value >>> 1;
    }
    return value;
  });

  function* decode(entry, split) {
    const bytes = entry.bytes || new Uint8Array(entry.size);
    let crc = 0xffffffff;
    if (entry.bytes) {
      for (let i = 0; i < bytes.length; i++) {
        crc = crcTable[(crc ^ bytes[i]) & 255] ^ (crc >>> 8);
        if (split && i % 786432 === 786431) yield;
      }
      return {bytes, crc: crc ^ 0xffffffff};
    }
    let offset = 0;
    // Keep the intermediate binary string small and split on base64 quanta.
    for (let start = 0; start < entry.encoded.length; start += 65536) {
      const chunk = atob(entry.encoded.slice(start, start + 65536));
      for (let i = 0; i < chunk.length; i++) {
        const byte = chunk.charCodeAt(i);
        bytes[offset++] = byte;
        crc = crcTable[(crc ^ byte) & 255] ^ (crc >>> 8);
      }
      if (split && (start + 65536) % (16 * 65536) === 0) yield;
    }
    if (offset !== bytes.length) throw new Error("Invalid image length");
    return {bytes, crc: crc ^ 0xffffffff};
  }

  function imageEntries(items, indices, positions) {
    if (items.length > 24) throw new Error("Invalid ZIP size");
    const entries = [];
    for (const index of indices) {
      const item = items[index];
      if (!item.ok) continue;
      entries.push({
        name: entryName(item, positions ? positions[index] : index + 1),
        size: imageSize(item), encoded: item.image_base64,
      });
    }
    return entries;
  }

  function create(items, indices = items.map((_, index) => index), positions = null, current) {
    const total = indices.reduce((sum, index) => items[index].ok ? sum + imageSize(items[index]) : sum, 0);
    if (!(total > 0 && total <= limit)) throw new Error("Invalid ZIP size");
    return archive(imageEntries(items, indices, positions), current);
  }

  function bundleEntries(data, positions, names) {
    const entries = imageEntries(data.items, data.items.map((_, index) => index), positions);
    if (!data.audit || entries.length !== data.succeeded) throw new Error("Incomplete batch");
    return addReports(entries, data, names);
  }

  function packEntries(data, folder) {
    const variants = data.variants;
    if (!/^[a-z0-9-]+$/.test(folder) || !data.audit || !variants.length ||
        variants.length !== data.summary.variants.length || variants.length !== data.audit.items.length) {
      throw new Error("Incomplete export pack");
    }
    const seen = new Set();
    const entries = variants.map(({summary, mime_type, image_base64}, index) => {
      const filename = summary.filename;
      const ext = extensions.get(mime_type);
      const key = filename.normalize("NFC").toLowerCase();
      if (!ext || !filename.endsWith("." + ext) || !/^[\p{L}\p{N}_-]+\.[a-z]+$/u.test(filename) ||
          seen.has(key) || filename !== data.summary.variants[index].filename ||
          summary.id !== data.audit.items[index].id) {
        throw new Error("Invalid export variant");
      }
      seen.add(key);
      const size = decodedSize(image_base64);
      if (size !== summary.bytes || size !== summary.report.after.bytes) throw new Error("Invalid image length");
      return {name: encoder.encode(folder + "/" + filename), size, encoded: image_base64};
    });
    return addReports(entries, data, {
      audit: folder + "/audit.json", sheet: folder + "/contact-sheet.png",
    });
  }

  function addReports(entries, data, names) {
    const bytes = encoder.encode(JSON.stringify(data.audit, null, 2));
    entries.push({name: encoder.encode(names.audit), size: bytes.length, bytes});
    if (data.contact_sheet_base64 != null) {
      const encoded = data.contact_sheet_base64;
      entries.push({name: encoder.encode(names.sheet), size: decodedSize(encoded), encoded});
    }
    return entries;
  }

  function bundleSize(entries) {
    // Include local and central headers, both copies of each name and EOCD.
    return entries.reduce((sum, entry) => sum + entry.size + 76 + 2 * entry.name.length, 22);
  }

  function planArchive(entries) {
    try {
      const size = bundleSize(entries());
      return {size, invalid: !Number.isFinite(size), oversized: size > limit};
    } catch {
      return {invalid: true};
    }
  }

  function createBundle(data, positions, names, current) {
    return createArchive(bundleEntries(data, positions, names), current);
  }

  function createArchive(entries, current) {
    if (!(bundleSize(entries) <= limit)) throw new Error("Invalid ZIP size");
    return archive(entries, current);
  }

  function archive(entries, current) {
    const split = bundleSize(entries) > 2 * 1024 * 1024;
    const writer = writeArchive(entries, split);
    return split ? finishArchive(writer, current) : writer.next().value;
  }

  async function finishArchive(writer, current) {
    let start = performance.now();
    for (;;) {
      const step = writer.next();
      if (step.done) return step.value;
      if (performance.now() - start < 8) continue;
      // A task boundary lets input and painting run between chunks. Repeated
      // priority continuations can still starve animation frames.
      await new Promise(resolve => setTimeout(resolve, 0));
      if (current && !current()) return null;
      start = performance.now();
    }
  }

  function* writeArchive(entries, split) {
    const parts = [];
    const directory = [];
    let offset = 0;
    let directorySize = 0;
    for (const entry of entries) {
      const {name} = entry;
      const {bytes, crc} = yield* decode(entry, split);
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
      if (split) yield;
    }
    const end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, directory.length, true);
    end.setUint16(10, directory.length, true);
    end.setUint32(12, directorySize, true);
    end.setUint32(16, offset, true);
    return new Blob([...parts, ...directory, end], {type: "application/zip"});
  }

  return {
    plan, create, createBundle,
    planBundle: (data, positions, names) => planArchive(() => bundleEntries(data, positions, names)),
    planPack: (data, folder) => planArchive(() => packEntries(data, folder)),
    createPack: (data, folder, current) => createArchive(packEntries(data, folder), current),
  };
})();
