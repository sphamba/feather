// One record only (the current study). A list of studies can use more keys in the same store.
const KEY = 'current'

function database() {
  return new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('feather', 1)
    request.addEventListener('upgradeneeded', () => request.result.createObjectStore('studies'))
    request.addEventListener('success', () => resolve(request.result))
    request.addEventListener('error', () => reject(request.error))
  })
}

async function run<T>(mode: IDBTransactionMode, action: (store: IDBObjectStore) => IDBRequest<T>) {
  const db = await database()
  try {
    return await new Promise<T>((resolve, reject) => {
      const transaction = db.transaction('studies', mode)
      const request = action(transaction.objectStore('studies'))
      transaction.addEventListener('complete', () => resolve(request.result))
      transaction.addEventListener('error', () => reject(transaction.error))
      transaction.addEventListener('abort', () => reject(transaction.error))
    })
  } finally {
    db.close()
  }
}

export const loadStudy = () => run<Uint8Array | undefined>('readonly', (store) => store.get(KEY))
export const saveStudy = (bytes: Uint8Array) => run('readwrite', (store) => store.put(bytes, KEY))
export const removeStudy = () => run('readwrite', (store) => store.delete(KEY))
