import type { ReactNode } from 'react'
import * as DialogPrimitive from '@radix-ui/react-dialog'
import { X } from 'lucide-react'
import { Button } from './button'
import { cn } from '../../lib/utils'

type DialogProps = {
  title: string
  description: string
  children: ReactNode
  onDismiss: () => void
  locked?: boolean
  sheet?: boolean
  className?: string
}

export function Dialog({ title, description, children, onDismiss, locked, sheet, className }: DialogProps) {
  return (
    <DialogPrimitive.Root open onOpenChange={open => { if (!open && !locked) onDismiss() }}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="dialog-overlay fixed inset-0 z-20 bg-[#112547]/25" />
        <DialogPrimitive.Content
          className={cn(
            'fixed z-30 overflow-y-auto bg-card p-7 shadow-dialog outline-none',
            sheet
              ? 'sheet-content inset-y-0 right-0 flex w-[412px] max-w-[95vw] flex-col'
              : 'dialog-content top-1/2 left-1/2 max-h-[92vh] w-[420px] max-w-[95vw] -translate-1/2 rounded-2xl',
            className,
          )}
        >
          <DialogPrimitive.Title className="pr-8 text-xl font-semibold">{title}</DialogPrimitive.Title>
          <DialogPrimitive.Description className="mt-2 text-sm leading-relaxed text-muted-foreground">
            {description}
          </DialogPrimitive.Description>
          <DialogPrimitive.Close asChild>
            <Button aria-label="关闭" className="absolute top-5 right-5" variant="ghost" size="icon" disabled={locked}>
              <X className="size-5" />
            </Button>
          </DialogPrimitive.Close>
          {children}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}
