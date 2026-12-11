/**
 * The exchange's record of what the engine has published.
 *
 * Early variant: held in memory for the life of the process; it starts empty
 * on every exchange start. Persistent storage (and the per-run archive layout
 * of technical_document.md §9) comes later.
 *
 * Batch rules (the engine's contract, `engine::publish`):
 * - batches arrive in sequence, starting at 1;
 * - a batch the engine re-sends after a lost acknowledgement carries the same
 *   sequence and the identical body: it is a duplicate and changes nothing;
 * - anything else that breaks the sequence, or a URL reused for different
 *   content, is a conflict and is rejected whole.
 */

/** One published document, as the engine sent it. */
export interface PublishedDocument {
  document_id: number;
  url: string;
  channel: string;
  published_at: string;
  html: string;
  html_sha256: string;
}

export interface DocumentBatch {
  sequence: number;
  as_of: string;
  documents: PublishedDocument[];
}

/** A stored document plus the batch that delivered it. */
export interface StoredDocument extends PublishedDocument {
  /** The batch that delivered it. */
  sequence: number;
}

export type AcceptResult =
  | { status: 'accepted'; added: number }
  | { status: 'duplicate' }
  | { status: 'conflict'; reason: string };

export class ArtifactStore {
  /** Body hash of every accepted batch, by sequence. */
  private readonly batches = new Map<number, string>();
  private readonly byUrl = new Map<string, StoredDocument>();
  private readonly byId = new Map<number, StoredDocument>();

  /** Sequence of the last accepted batch (0 before the first). */
  get lastSequence(): number {
    return this.batches.size;
  }

  /**
   * Apply a parsed, authenticated batch whose raw body hashes to `bodySha256`.
   * All or nothing: a conflict leaves the store unchanged.
   */
  accept(batch: DocumentBatch, bodySha256: string): AcceptResult {
    const seen = this.batches.get(batch.sequence);
    if (seen !== undefined) {
      return seen === bodySha256
        ? { status: 'duplicate' }
        : { status: 'conflict', reason: `sequence ${batch.sequence} already received with a different body` };
    }
    if (batch.sequence !== this.lastSequence + 1) {
      return { status: 'conflict', reason: `expected sequence ${this.lastSequence + 1}` };
    }
    const fresh: PublishedDocument[] = [];
    const inBatch = new Set<string>();
    for (const doc of batch.documents) {
      const known = this.byUrl.get(doc.url) ?? this.byId.get(doc.document_id);
      if (known !== undefined || inBatch.has(doc.url)) {
        return { status: 'conflict', reason: `document ${doc.document_id} (${doc.url}) already published` };
      }
      inBatch.add(doc.url);
      fresh.push(doc);
    }
    this.batches.set(batch.sequence, bodySha256);
    for (const doc of fresh) {
      const stored: StoredDocument = { ...doc, sequence: batch.sequence };
      this.byUrl.set(doc.url, stored);
      this.byId.set(doc.document_id, stored);
    }
    return { status: 'accepted', added: fresh.length };
  }

  /** Every document, in publication order (then by id). */
  list(): StoredDocument[] {
    return [...this.byId.values()].sort(
      (a, b) => a.published_at.localeCompare(b.published_at) || a.document_id - b.document_id,
    );
  }

  get(documentId: number): StoredDocument | undefined {
    return this.byId.get(documentId);
  }

  get size(): number {
    return this.byId.size;
  }
}
