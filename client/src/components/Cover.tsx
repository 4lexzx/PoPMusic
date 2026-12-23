import { useLayoutEffect, useRef, useState } from 'react'
import { Heart, Music2 } from '../icons'
import { hd } from '../api'
import { useArtQuality } from '../ui'

interface Props {
  src?: string
  size?: number
  className?: string
  alt?: string
  /** Pide la carátula en alta resolución (por defecto sí). */
  sharp?: boolean
}

/** URLs ya vistas esta sesión: al volver a montar la carátula no parpadea. */
const seenUrls = new Set<string>()

/** Carátula con fundido al cargar y respaldo si falla. */
export function Cover({ src, size, className = '', alt = '', sharp = true }: Props) {
  const quality = useArtQuality()
  // Las miniaturas pequeñas no necesitan 1400 px: se limita al doble del tamaño visible.
  const px = size ? Math.min(quality, Math.max(200, Math.round(size * 2 / 100) * 100)) : quality
  const url = sharp ? hd(src, px) : src
  const [loaded, setLoaded] = useState(() => !!url && seenUrls.has(url))
  const [failed, setFailed] = useState(false)
  const style = size ? { width: size, height: size } : undefined
  const imgRef = useRef<HTMLImageElement>(null)

  // Si la imagen ya está en caché (o se vio antes), se muestra sin fundido:
  // navegar entre Biblioteca e Inicio no hace parpadear las portadas.
  useLayoutEffect(() => {
    const el = imgRef.current
    if (url && (seenUrls.has(url) || (el && el.complete && el.naturalWidth > 0))) {
      seenUrls.add(url)
      setLoaded(true)
    } else {
      setLoaded(false)
    }
  }, [url])

  if (!src || failed) {
    return <div className={`cover cover-empty ${className}`} style={style}><Music2 size={(size || 120) / 3.2} /></div>
  }
  return (
    <div className={`cover ${loaded ? 'is-loaded' : ''} ${className}`} style={style}>
      <img
        ref={imgRef}
        src={url}
        alt={alt}
        loading="lazy"
        decoding="async"
        draggable={false}
        onLoad={() => {
          if (url) { if (seenUrls.size > 4000) seenUrls.clear(); seenUrls.add(url) }
          setLoaded(true)
        }}
        onError={() => setFailed(true)}
      />
    </div>
  )
}

/**
 * Portada de playlist hecha con sus carátulas, como Liner: 1 carátula ocupa
 * todo; 2 van en dos columnas; con 3 la primera ocupa la columna izquierda;
 * con 4 o más, cuadrícula 2×2. Separadas por una línea fina.
 */
export function Collage({ covers, size }: { covers: string[]; size?: number }) {
  // Una carátula por álbum: varias canciones del mismo disco no repiten portada.
  const unique = [...new Set(covers.filter(Boolean))].slice(0, 4)
  const style = size ? { width: size, height: size } : undefined
  if (unique.length <= 1) return <Cover src={unique[0]} size={size} />
  const cell = size ? (unique.length === 2 ? size : size / 2) : 300
  return (
    <div className={`cover collage n${unique.length}`} style={style}>
      {unique.map((c) => <div key={c} className="collageCell"><Cover src={c} size={cell} /></div>)}
    </div>
  )
}

/** Portada generada para "Me gusta": degradado con brillo y un corazón. */
export function LikedCover({ size }: { size?: number }) {
  return (
    <div className="cover likedCover" style={size ? { width: size, height: size } : undefined}>
      <span className="glow g1" /><span className="glow g2" /><span className="glow g3" />
      <Heart size={(size || 160) * 0.34} fill="currentColor" strokeWidth={0} />
    </div>
  )
}
