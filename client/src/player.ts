/** En Electron hay yt-dlp y se puede sonar la canción completa. */
export const hasFullAudio = !!window.popApi?.resolveAudio

/**
 * Resuelve el audio completo de una canción con yt-dlp (proceso principal).
 * `fresh` ignora la caché, para cuando la URL anterior caducó.
 * `priority` 'play' entra en el acto; el resto espera a que libre hueco.
 */
export async function resolveAudio(
  artist: string,
  title: string,
  fresh = false,
  priority: 'play' | 'next' | 'hover' | 'idle' = 'play',
  durationMs = 0,
): Promise<string | null> {
  if (!window.popApi?.resolveAudio) return null
  try {
    return (await window.popApi.resolveAudio(artist, title, fresh, priority, durationMs)) || null
  } catch {
    return null
  }
}
