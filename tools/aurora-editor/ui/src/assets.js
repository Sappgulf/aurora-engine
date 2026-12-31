const modelLimit = 16 * 1024 * 1024;
const storage = "aurora:editor:project:v1";
let database;

function openDatabase() {
  database ??= new Promise((resolve, reject) => {
    const request = indexedDB.open("aurora-editor", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("draft");
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
  });
  return database;
}

export async function loadDraft() {
  const db = await openDatabase();
  return new Promise((resolve, reject) => {
    const request = db.transaction("draft").objectStore("draft").get("project");
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      try { resolve(request.result ?? localStorage.getItem(storage)); }
      catch (error) { reject(error); }
    };
  });
}

export async function saveDraft(json) {
  const db = await openDatabase();
  return new Promise((resolve, reject) => {
    const transaction = db.transaction("draft", "readwrite");
    transaction.oncomplete = () => resolve();
    transaction.onabort = () => reject(transaction.error);
    transaction.objectStore("draft").put(json, "project");
  });
}

export async function keepUnreadableDraft(json) {
  const db = await openDatabase();
  return new Promise((resolve, reject) => {
    const transaction = db.transaction("draft", "readwrite");
    transaction.oncomplete = () => resolve();
    transaction.onabort = () => reject(transaction.error);
    transaction.objectStore("draft").put(json, "unreadable");
  });
}

function dataUrl(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error);
    reader.onload = () => resolve(reader.result);
    reader.readAsDataURL(blob);
  });
}

export async function importModel(files) {
  const models = files.filter((file) => /\.(gltf|glb)$/i.test(file.name));
  if (models.length !== 1) throw new Error("Select one GLB or glTF model and all of its local dependencies.");
  if (files.reduce((total, file) => total + file.size, 0) > modelLimit) {
    throw new Error("Model and dependencies exceed 16 MiB.");
  }
  const [model] = models;
  let blob = model;
  if (/\.gltf$/i.test(model.name)) {
    const document = JSON.parse(await model.text());
    const requested = new Map();
    const packaged = new Map();
    let estimatedSize = model.size;
    for (const { entries, image } of [
      { entries: document.buffers ?? [], image: false },
      { entries: document.images ?? [], image: true },
    ]) {
      for (const entry of entries) {
        if (!entry.uri || entry.uri.startsWith("data:")) continue;
        const relative = decodeURIComponent(entry.uri);
        if (/^\/|^[a-z]+:|[\\?#]/i.test(relative)) throw new Error("Provide local model dependencies. Remote URLs are unsupported.");
        const name = relative.split("/").at(-1);
        // A flat file picker cannot disambiguate two folders containing the
        // same filename. Never silently bind both materials to one texture.
        const path = relative.split("/").filter(part => part && part !== ".").join("/");
        if (requested.has(name) && requested.get(name) !== path) {
          throw new Error(`Multiple dependencies use the filename ${name}. Export a GLB or rename the dependencies.`);
        }
        requested.set(name, path);
        const matches = files.filter((file) => file.name === name);
        if (matches.length !== 1) throw new Error(`Select one local file named ${name} with the model.`);
        const mime = !image ? "application/octet-stream" : /\.jpe?g$/i.test(name) ? "image/jpeg" : "image/png";
        const [source] = matches;
        // Include repeated references when enforcing the serialized size limit.
        const extra = 4 * Math.ceil(source.size / 3) + mime.length + 13 - entry.uri.length;
        estimatedSize += extra;
        if (estimatedSize > modelLimit) throw new Error("The packaged model exceeds 16 MiB. Export a compact GLB.");
        const key = `${mime}/${name}`;
        if (!packaged.has(key)) packaged.set(key, await dataUrl(source.slice(0, source.size, mime)));
        entry.uri = packaged.get(key);
      }
    }
    blob = new Blob([JSON.stringify(document)], { type: "model/gltf+json" });
  }
  if (blob.size > modelLimit) throw new Error("The packaged model exceeds 16 MiB. Export a compact GLB.");
  const encoded = await dataUrl(blob);
  const name = Array.from(model.name.replace(/\.(gltf|glb)$/i, "")).slice(0, 80).join("").trim() || "Imported model";
  return { name, data: encoded.slice(encoded.indexOf(",") + 1) };
}

const soundLimit = 8 * 1024 * 1024;

export async function importSound(file) {
  if (file.size > soundLimit) throw new Error("The sound exceeds 8 MiB. Use a shorter or compressed file.");
  const encoded = await dataUrl(file);
  const name = Array.from(file.name.replace(/\.[^.]+$/, "")).slice(0, 80).join("").trim() || "Imported sound";
  return { name, data: encoded.slice(encoded.indexOf(",") + 1) };
}
