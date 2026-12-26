import { useEffect, useId, useState } from 'react'
import type { Bridge, FontInfo, FontState } from './bridge'

// A face is shared by every category that selects it. Changing only the scale
// must not reload a multi-megabyte font. Remove it when no category uses it.
function PreviewFace({ api, family, font, info }: { api: Bridge; family: string; font: string; info?: FontInfo }) {
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    if (typeof FontFace === 'undefined' || !document.fonts) return
    let active = true
    let loaded: FontFace | undefined
    async function load() {
      try {
        const bytes = await api.previewFont(font)
        if (!active) return
        return await new FontFace(family, bytes).load()
      } catch {
        // Some Windows collections are available to the browser only by name.
        if (active && info?.source === 'system') {
          return new FontFace(family, 'local(' + JSON.stringify(info.name) + ')').load()
        }
      }
    }
    setFailed(false)
    load().catch(() => undefined).then(face => {
      if (!active) return
      if (face) {
        document.fonts.add(face)
        loaded = face
      } else setFailed(true)
    })
    return () => {
      active = false
      if (loaded) document.fonts.delete(loaded)
    }
  }, [api, family, font, info])
  if (!failed) return null
  return <p className="mt-1 text-xs text-amber-800">{info?.name || '所选字体'}无法预览，暂用系统字体显示。请在游戏中确认。</p>
}

export function FontPreview({ api, settings, fonts }: FontState & { api: Bridge }) {
  const prefix = 'DropLingo' + useId().replace(/[^a-z0-9]/gi, '')
  const selected = new Set(Object.values(settings).map(style => style.font))
  const family = (font: string) => prefix + 'Font' + (fonts.findIndex(f => f.font === font) + 1)
  function style({ font, scale }: FontState['settings']['dialogue'], size: number) {
    return { fontSize: size * scale / 100 + 'px', fontFamily: font === 'original' ? undefined : family(font) + ', sans-serif' }
  }
  return (
    <section aria-label="字体预览" className="mt-3 shrink-0">
      <div className="novel-preview relative isolate grid gap-2 overflow-hidden rounded-xl px-4 pt-2 pb-3 text-white">
        <div className="text-right text-blue-50" style={style(settings.interface, 12)}>回看　自动　存档</div>
        <div className="mx-auto rounded-lg border border-white/65 bg-white/90 px-8 py-1 text-slate-800"
          style={style(settings.choice, 14)}>去站台等她</div>
        <div className="rounded-lg border border-white/20 bg-[#101d3b]/80 px-3 py-2">
          <p className="text-amber-200" style={style(settings.name, 14)}>小葵</p>
          <p className="mt-0.5" style={style(settings.dialogue, 17)}>末班列车还没到。我们再等一会儿吧。</p>
        </div>
      </div>
      {Array.from(selected).map(font => font === 'original' ? null : (
        <PreviewFace key={font} api={api} font={font} family={family(font)} info={fonts.find(f => f.font === font)} />
      ))}
      {selected.has('original') && <p className="mt-1 text-xs text-muted-foreground">游戏原字体仅用系统字体示意。</p>}
    </section>
  )
}
