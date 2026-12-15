import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { dirname, relative, resolve } from 'node:path'
import test, { describe } from 'node:test'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'
import { mockGraphQLRequest } from '../src/api/mockTransport.ts'
import {
  CreateEnrollmentMutationDocument,
  CreateOrderMutationDocument,
  SignInWithPlatformMutationDocument
} from '../src/api/operations.ts'
import { canRequestPayment } from '../src/domain/payment.ts'

const HERE = dirname(fileURLToPath(import.meta.url))
const MINIPROGRAM_ROOT = resolve(HERE, '..')
const SRC_ROOT = resolve(MINIPROGRAM_ROOT, 'src')

const ORDER_PAY_PAGE = 'src/pages/order-pay/index.tsx'
const PAYMENT_DOMAIN_FILE = 'src/domain/payment.ts'

const CREATE_ORDER_EXCLUDED_FILES = new Set([
  'src/api/real.ts',
  'src/api/mockTransport.ts',
  'src/api/client.ts'
])

interface CallSite {
  file: string
  line: number
  snippet: string
}

function collectSrcFiles(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const fullPath = resolve(dir, entry.name)
    if (entry.isDirectory()) {
      collectSrcFiles(fullPath, out)
      continue
    }
    if (entry.name.endsWith('.ts') || entry.name.endsWith('.tsx')) {
      out.push(fullPath)
    }
  }
  return out
}

function toRelPath(fullPath: string): string {
  return relative(MINIPROGRAM_ROOT, fullPath).replaceAll('\\', '/')
}

function parseSource(filePath: string, source: string): ts.SourceFile {
  const kind = filePath.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS
  return ts.createSourceFile(filePath, source, ts.ScriptTarget.Latest, false, kind)
}

function memberAccessName(expr: ts.Expression): string | null {
  if (ts.isPropertyAccessExpression(expr)) return expr.name.text
  if (ts.isElementAccessExpression(expr) && ts.isStringLiteralLike(expr.argumentExpression)) {
    return expr.argumentExpression.text
  }
  return null
}

function findTaroRequestPaymentCalls(filePath: string, source: string): CallSite[] {
  const sourceFile = parseSource(filePath, source)
  const hits: CallSite[] = []

  const visit = (node: ts.Node): void => {
    if (ts.isCallExpression(node)) {
      const callee = node.expression
      if (
        (ts.isPropertyAccessExpression(callee) || ts.isElementAccessExpression(callee)) &&
        ts.isIdentifier(callee.expression) &&
        callee.expression.text === 'Taro' &&
        memberAccessName(callee) === 'requestPayment'
      ) {
        const { line } = sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile))
        hits.push({ file: filePath, line: line + 1, snippet: callee.getText(sourceFile) })
      }
    }
    ts.forEachChild(node, visit)
  }

  visit(sourceFile)
  return hits
}

function findCreateOrderCalls(filePath: string, source: string): CallSite[] {
  const sourceFile = parseSource(filePath, source)
  const hits: CallSite[] = []

  const visit = (node: ts.Node): void => {
    if (ts.isCallExpression(node)) {
      const callee = node.expression
      if (
        (ts.isPropertyAccessExpression(callee) || ts.isElementAccessExpression(callee)) &&
        memberAccessName(callee) === 'createOrder'
      ) {
        const { line } = sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile))
        hits.push({ file: filePath, line: line + 1, snippet: callee.getText(sourceFile) })
      }
    }
    ts.forEachChild(node, visit)
  }

  visit(sourceFile)
  return hits
}

function extractFunctionText(sourceFile: ts.SourceFile, name: string): string | null {
  let found: string | null = null
  const visit = (node: ts.Node): void => {
    if (found !== null) return
    if (ts.isFunctionDeclaration(node) && node.name?.text === name) {
      found = node.getText(sourceFile)
      return
    }
    ts.forEachChild(node, visit)
  }
  visit(sourceFile)
  return found
}

function collectIdentifiersAndMemberChains(filePath: string, source: string): {
  identifiers: Set<string>
  memberChains: Set<string>
} {
  const sourceFile = parseSource(filePath, source)
  const identifiers = new Set<string>()
  const memberChains = new Set<string>()

  const visit = (node: ts.Node): void => {
    if (ts.isIdentifier(node)) {
      identifiers.add(node.text)
    } else if (ts.isPropertyAccessExpression(node)) {
      memberChains.add(node.getText(sourceFile).replace(/\s+/g, ''))
    }
    ts.forEachChild(node, visit)
  }

  visit(sourceFile)
  return { identifiers, memberChains }
}

describe('Guard 1: Money-action call-site allowlist', () => {
  test('Taro.requestPayment( appears ONLY in src/pages/order-pay/index.tsx', () => {
    const files = collectSrcFiles(SRC_ROOT)
    assert.ok(files.length > 0, 'expected to scan miniprogram/src files')

    const hits = files.flatMap((fullPath) => {
      const rel = toRelPath(fullPath)
      return findTaroRequestPaymentCalls(rel, readFileSync(fullPath, 'utf8'))
    })

    const hitFiles = [...new Set(hits.map((h) => h.file))].sort()
    assert.deepEqual(
      hitFiles,
      [ORDER_PAY_PAGE],
      `Taro.requestPayment( is restricted to ${ORDER_PAY_PAGE}. Found:\n` +
        hits.map((h) => `  - ${h.file}:${h.line} (${h.snippet})`).join('\n')
    )
  })

  test('.createOrder( appears ONLY in src/pages/order-pay/index.tsx outside API/mock definitions', () => {
    const files = collectSrcFiles(SRC_ROOT).filter((fullPath) => {
      const rel = toRelPath(fullPath)
      if (CREATE_ORDER_EXCLUDED_FILES.has(rel)) return false
      if (rel.startsWith('src/api/generated/')) return false
      return true
    })
    assert.ok(files.length > 0, 'expected to scan miniprogram/src files')

    const hits = files.flatMap((fullPath) => {
      const rel = toRelPath(fullPath)
      return findCreateOrderCalls(rel, readFileSync(fullPath, 'utf8'))
    })

    const hitFiles = [...new Set(hits.map((h) => h.file))].sort()
    assert.deepEqual(
      hitFiles,
      [ORDER_PAY_PAGE],
      `.createOrder( call sites are restricted to ${ORDER_PAY_PAGE}. Found:\n` +
        hits.map((h) => `  - ${h.file}:${h.line} (${h.snippet})`).join('\n')
    )
  })

  test('call-site scanners catch real calls and ignore comments and type declarations', () => {
    const bad = `
      async function pay() {
        await api.createOrder('enr-1', true)
        await Taro.requestPayment({ timeStamp: '1' })
        await Taro?.requestPayment({ timeStamp: '2' })
      }
    `
    assert.equal(findCreateOrderCalls('src/pages/other/index.tsx', bad).length, 1)
    assert.equal(findTaroRequestPaymentCalls('src/pages/other/index.tsx', bad).length, 2)

    const benign = `
      // Taro.requestPayment({ timeStamp: '1' })
      /* api.createOrder('enr-1') */
      export interface Api {
        createOrder(enrollmentId: string): Promise<void>
      }
      const doc = 'mutation { createOrder(input: $input) { result { id } } }'
    `
    assert.equal(findCreateOrderCalls('src/domain/models.ts', benign).length, 0)
    assert.equal(findTaroRequestPaymentCalls('src/domain/models.ts', benign).length, 0)
  })
})

describe('Guard 2: Pre-payment gate snapshot discipline', () => {
  test('canRequestPayment and preCreateDepositGate never read offering.depositEnabled or CatalogItem', () => {
    const paymentPath = resolve(MINIPROGRAM_ROOT, PAYMENT_DOMAIN_FILE)
    const paymentSource = readFileSync(paymentPath, 'utf8')
    const paymentAst = parseSource(PAYMENT_DOMAIN_FILE, paymentSource)

    const canRequestFn = extractFunctionText(paymentAst, 'canRequestPayment')
    assert.ok(canRequestFn, 'canRequestPayment must exist in src/domain/payment.ts')
    const canRequestSymbols = collectIdentifiersAndMemberChains(PAYMENT_DOMAIN_FILE, canRequestFn)
    assert.ok(canRequestSymbols.identifiers.has('orderKind'), 'canRequestPayment must gate on Order.orderKind snapshot')
    assert.equal(
      canRequestSymbols.identifiers.has('depositEnabled'),
      false,
      'canRequestPayment must not read depositEnabled (use Order.orderKind snapshot)'
    )
    assert.equal(
      canRequestSymbols.identifiers.has('depositAmountCents'),
      false,
      'canRequestPayment must not read offering/catalog depositAmountCents'
    )
    assert.equal(canRequestSymbols.identifiers.has('offering'), false)
    assert.equal(canRequestSymbols.identifiers.has('CatalogItem'), false)

    const preCreateFn = extractFunctionText(paymentAst, 'preCreateDepositGate')
    assert.ok(preCreateFn, 'preCreateDepositGate must exist in src/domain/payment.ts')
    const preCreateSymbols = collectIdentifiersAndMemberChains(PAYMENT_DOMAIN_FILE, preCreateFn)
    assert.ok(preCreateSymbols.identifiers.has('paymentMode'), 'preCreateDepositGate must gate on Enrollment.paymentMode')
    assert.equal(preCreateSymbols.identifiers.has('depositEnabled'), false)
    assert.equal(preCreateSymbols.identifiers.has('offering'), false)
    assert.equal(preCreateSymbols.identifiers.has('CatalogItem'), false)

    const domainSymbols = collectIdentifiersAndMemberChains(PAYMENT_DOMAIN_FILE, paymentSource)
    assert.equal(domainSymbols.memberChains.has('offering.depositEnabled'), false)
    assert.equal(domainSymbols.memberChains.has('CatalogItem.depositAmountCents'), false)
    assert.equal(domainSymbols.identifiers.has('CatalogItem'), false)
  })

  test('order-pay page payment dispatch uses order snapshot, never live offering/catalog fields', () => {
    const orderPayPath = resolve(MINIPROGRAM_ROOT, ORDER_PAY_PAGE)
    const orderPaySource = readFileSync(orderPayPath, 'utf8')
    const { identifiers, memberChains } = collectIdentifiersAndMemberChains(ORDER_PAY_PAGE, orderPaySource)

    for (const forbidden of [
      'depositEnabled',
      'depositAmountCents',
      'CatalogItem',
      'offering',
      'getEvent',
      'getCourse'
    ]) {
      assert.equal(
        identifiers.has(forbidden),
        false,
        `${ORDER_PAY_PAGE} must not reference live offering/catalog field "${forbidden}" in payment gating`
      )
    }
    assert.equal(memberChains.has('offering.depositEnabled'), false)
    assert.equal(memberChains.has('CatalogItem.depositAmountCents'), false)

    assert.ok(identifiers.has('canRequestPayment'), `${ORDER_PAY_PAGE} must gate Taro.requestPayment via canRequestPayment`)
    assert.ok(identifiers.has('orderKind'), `${ORDER_PAY_PAGE} must inspect order.orderKind snapshot`)
    assert.ok(identifiers.has('amountCents'), `${ORDER_PAY_PAGE} must inspect order.amountCents snapshot`)
  })

  test('canRequestPayment blocks unacknowledged deposit orders and permits acknowledged ones', () => {
    assert.equal(
      canRequestPayment({ order: { orderKind: 'deposit' }, ack: false, hasCredential: true, paying: false }),
      false
    )
    assert.equal(
      canRequestPayment({ order: { orderKind: 'deposit' }, ack: true, hasCredential: true, paying: false }),
      true
    )
    assert.equal(
      canRequestPayment({ order: { orderKind: 'enrollment' }, ack: false, hasCredential: true, paying: false }),
      true
    )
  })
})

describe('Guard 3: mockTransport mirrors backend deposit-consent gate', () => {
  test('createOrder for a deposit enrollment rejects without depositConsent: true and succeeds with it', () => {
    mockGraphQLRequest(SignInWithPlatformMutationDocument, { platform: 'wechat', code: 'mock-login' })

    const enrolled = mockGraphQLRequest<{
      createEnrollment: { result: { id: string; paymentMode: string | null } | null }
    }>(CreateEnrollmentMutationDocument, {
      input: { userId: 'user-1', eventId: 'event-deposit', ageConfirmed: true }
    })
    assert.equal(enrolled.createEnrollment.result?.paymentMode, 'deposit')
    const enrollmentId = enrolled.createEnrollment.result?.id ?? 'enrollment-1'

    type CreateOrderResponse = {
      createOrder: {
        result: { id: string; orderKind: string; amountCents: number } | null
        errors: Array<{ code: string | null; message: string | null }>
        metadata: { credential: string | null } | null
      }
    }

    const withoutConsent = mockGraphQLRequest<CreateOrderResponse>(CreateOrderMutationDocument, {
      input: { enrollmentId }
    })
    assert.equal(withoutConsent.createOrder.result, null)
    assert.equal(withoutConsent.createOrder.errors[0]?.code, 'order_deposit_consent_required')

    const falseConsent = mockGraphQLRequest<CreateOrderResponse>(CreateOrderMutationDocument, {
      input: { enrollmentId, depositConsent: false }
    })
    assert.equal(falseConsent.createOrder.result, null)
    assert.equal(falseConsent.createOrder.errors[0]?.code, 'order_deposit_consent_required')

    const withConsent = mockGraphQLRequest<CreateOrderResponse>(CreateOrderMutationDocument, {
      input: { enrollmentId, depositConsent: true }
    })
    assert.deepEqual(withConsent.createOrder.errors, [])
    assert.equal(withConsent.createOrder.result?.orderKind, 'deposit')
    assert.ok((withConsent.createOrder.result?.amountCents ?? 0) > 0)
    assert.ok(withConsent.createOrder.metadata?.credential)
  })
})
