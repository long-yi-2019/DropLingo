import { useEffect, useRef, useState } from 'react'
import type { LibraryApi, LibraryCover } from './library'

// Only visible shelf entries hold decoded artwork. Share an in-flight read with the header.
type Load = NonNullable<LibraryApi['cover']>
const loading = new WeakMap<Load, Map<string, Promise<LibraryCover | null>>>()
function read(load: Load, path: string) {
  const requests = loading.get(load) ?? new Map<string, Promise<LibraryCover | null>>()
  loading.set(load, requests)
  const previous = requests.get(path)
  if (previous) return previous
  const pending = load(path).catch(() => null).finally(() => requests.delete(path))
  requests.set(path, pending)
  return pending
}

export function Artwork({ load, path, banner = false }: {load?: Load; path: string; banner?: boolean}) {
  const [image, setImage] = useState<LibraryCover | null>(null)
  const marker = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (!load || !path) return
    let active = true
    let revision = 0
    const show = (visible: boolean) => {
      const ticket = ++revision
      if (!visible) { setImage(null); return }
      void read(load, path).then(data => {
        if (!active || ticket !== revision || !data || (banner && data.kind !== 'cover')) return
        if (/^data:image\/(png|jpeg|webp);base64,[a-zA-Z0-9+/]+=*$/.test(data.src)) setImage(data)
      })
    }
    let observer: IntersectionObserver | undefined
    if (!banner && marker.current && typeof IntersectionObserver !== 'undefined') {
      observer = new IntersectionObserver(entries => show(entries.some(e => e.isIntersecting)), { rootMargin:'100px' })
      observer.observe(marker.current)
    } else show(true)
    return () => { active = false; observer?.disconnect() }
  }, [load, path, banner])
  const fallback = () => {
    const src = image?.fallbackSrc
    setImage(src && /^data:image\/png;base64,[a-zA-Z0-9+/]+=*$/.test(src) ? { kind: 'cover', src } : null)
  }
  return <span ref={marker} className={banner ? 'banner-art' : 'shelf-art'} aria-hidden="true">
    {image && <img alt="" decoding="async" data-kind={image.kind} src={image.src} onError={fallback} />}
  </span>
}
