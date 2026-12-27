// Le lecteur, le même que celui des extraits de LiveCut : image par image, avec son son et ses
// vumètres.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AudioLines, ChevronFirst, ChevronLast, Download, Pause, Play, Share2, StepBack, StepForward, Volume1, Volume2, VolumeX, X } from 'lucide-react';
import { VuLive } from '@strata/ui';
import { useAudioOut } from './audio';
import type { Video } from './types';
import { fps as fpsOf, size, timecode, when } from './util';

export function Player({ v, share, onClose }: { v: Video; share?: () => void; onClose: () => void }) {
  const fps = fpsOf(v.info.fps);
  const total = Math.max(1, Math.round(v.info.duration * fps));
  const last = total - 1;
  const video = useRef<HTMLVideoElement>(null);
  const audio = useAudioOut(video);
  const read = useMemo(() => (audio.out ? () => audio.out!.peaks() : null), [audio.out]);
  const [frame, setFrame] = useState(0);
  const [playing, setPlaying] = useState(false);
  const frameOf = useCallback((t: number) => Math.min(last, Math.max(0, Math.floor(t * fps + 1e-3))), [fps, last]);

  // En lecture, l'image montrée.
  useEffect(() => {
    const el = video.current;
    if (!el) return;
    let h = 0;
    const follow = () => (h = el.requestVideoFrameCallback?.((_n, m) => (setFrame(frameOf(m.mediaTime)), follow())) ?? 0);
    follow();
    // Un son seul, ou un navigateur sans ce rappel.
    const time = () => (!v.info.video || !el.requestVideoFrameCallback) && setFrame(frameOf(el.currentTime));
    el.addEventListener('timeupdate', time);
    return () => {
      el.cancelVideoFrameCallback?.(h);
      el.removeEventListener('timeupdate', time);
    };
  }, [frameOf, v.info.video]);

  const seek = useCallback(
    (n: number) => {
      const el = video.current;
      if (!el) return;
      el.pause();
      const f = Math.min(last, Math.max(0, Math.round(n)));
      setFrame(f);
      // Un rien après le début de l'image, pour que ce soit bien elle.
      el.currentTime = f / fps + 0.0005;
    },
    [fps, last],
  );
  const toggle = useCallback(() => {
    const el = video.current;
    if (!el) return;
    if (!el.paused) return seek(frameOf(el.currentTime));
    if (frame >= last) el.currentTime = 0;
    void el.play().catch(() => {});
  }, [frame, last, seek, frameOf]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest('input, textarea') || e.ctrlKey || e.metaKey || e.altKey) return;
      const k = e.key.toLowerCase();
      const by = e.shiftKey ? Math.round(fps) : 1;
      if (k === ' ' || k === 'k') toggle();
      else if (k === 'arrowleft') seek(frame - by);
      else if (k === 'arrowright') seek(frame + by);
      else if (k === 'home') seek(0);
      else if (k === 'end') seek(last);
      else if (k === 'm') audio.setMuted(!audio.muted);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    addEventListener('keydown', key, true);
    return () => removeEventListener('keydown', key, true);
  }, [frame, last, fps, seek, toggle, audio]);

  const scrub = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.type === 'pointermove' && !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const r = e.currentTarget.getBoundingClientRect();
    seek(Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * last);
  };
  const at = `${(last ? frame / last : 0) * 100}%`;
  const Sound = audio.muted || !audio.volume ? VolumeX : audio.volume < 0.5 ? Volume1 : Volume2;
  return (
    <div className="veil st-modal-back" onPointerDown={onClose}>
      <div className="dlg pyr" role="dialog" aria-modal="true" aria-label={v.name} onPointerDown={(e) => e.stopPropagation()}>
        <h2>
          <span className="cut">{v.name}</span>
          <span className="sp" />
          {share && <button type="button" className="btn sm" onClick={share}><Share2 size={13} />Partager</button>}
          {v.may.download && <a className="btn sm" href={`/api/videos/${v.id}/file`} download><Download size={13} />Télécharger</a>}
          <button type="button" className="x" aria-label="Fermer" onClick={onClose}><X size={17} /></button>
        </h2>
        <div className="mon" onClick={toggle}>
          <video ref={video} src={`/api/videos/${v.id}/play`} preload="auto" playsInline onLoadedData={() => seek(0)} onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} />
          {!v.info.video && <span className="snd"><AudioLines size={56} strokeWidth={1.5} /></span>}
          <VuLive className="vus" overlay read={read} names={['L', 'R']} />
        </div>
        <div className="scr" role="slider" tabIndex={0} aria-label="Tête de lecture" aria-valuemin={0} aria-valuemax={last} aria-valuenow={frame} onPointerDown={scrub} onPointerMove={scrub}>
          <i style={{ width: at }} /><b style={{ left: at }} />
        </div>
        <div className="ply">
          <span className="big-tc">{timecode(frame, fps)}</span>
          <span className="cnt">Image {frame + 1} sur {total}</span>
          <div className="keys">
            <button type="button" title="Première image (Début)" onClick={() => seek(0)}><ChevronFirst size={16} /></button>
            <button type="button" title="Image précédente (←)" onClick={() => seek(frame - 1)}><StepBack size={16} /></button>
            <button type="button" className="go" title="Lire / pause (K, Espace)" onClick={toggle}>{playing ? <Pause size={16} /> : <Play size={16} />}</button>
            <button type="button" title="Image suivante (→)" onClick={() => seek(frame + 1)}><StepForward size={16} /></button>
            <button type="button" title="Dernière image (Fin)" onClick={() => seek(last)}><ChevronLast size={16} /></button>
          </div>
          <span className="sp" />
          <div className="vol">
            <button type="button" title={audio.muted ? 'Remettre le son (M)' : 'Couper le son (M)'} onClick={() => audio.setMuted(!audio.muted)}><Sound size={18} /></button>
            <input type="range" min={0} max={1} step={0.01} aria-label="Volume" value={audio.muted ? 0 : audio.volume} onChange={(e) => audio.setVolume(Number(e.target.value))} />
          </div>
        </div>
        <div className="foot">
          <span>{v.meta.author || v.site}</span>
          <span>{when(v.at)}</span>
          <span>Durée {timecode(total, fps)}</span>
          <span>{v.format}</span>
          <span>{size(v.size)}</span>
        </div>
      </div>
    </div>
  );
}
