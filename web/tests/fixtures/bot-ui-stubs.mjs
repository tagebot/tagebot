import { defineComponent, h } from 'vue'

const wrapper = (tag = 'div') => defineComponent({
  inheritAttrs: false,
  setup(_, { slots, attrs }) { return () => h(tag, attrs, slots.default?.()) },
})
export const NCard = wrapper()
export const NTable = wrapper('table')
export const NSpace = wrapper()
export const NTag = wrapper()
export const NEmpty = wrapper()
export const NAlert = wrapper()
export const NDivider = wrapper()
export const NForm = wrapper('form')
export const NFormItem = wrapper('label')
export const NButton = defineComponent({
  inheritAttrs: false,
  emits: ['click'],
  setup(_, { slots, attrs, emit }) {
    return () => h('button', { ...attrs, type: 'button', onClick: event => emit('click', event) }, slots.default?.())
  },
})
export const NModal = defineComponent({
  props: ['show', 'title'],
  emits: ['update:show'],
  setup(props, { slots }) { return () => props.show ? h('section', { role: 'dialog' }, [h('h2', props.title), slots.default?.()]) : null },
})
export const NPopconfirm = defineComponent({
  setup(_, { slots }) { return () => h('div', slots.trigger?.()) },
})
export const NInput = defineComponent({
  props: ['value', 'placeholder', 'type'], emits: ['update:value'],
  setup(props, { emit }) { return () => h('input', { value: props.value, placeholder: props.placeholder, type: props.type || 'text', onInput: e => emit('update:value', e.target.value) }) },
})
export const NInputNumber = defineComponent({
  inheritAttrs: false,
  props: ['value', 'min', 'max', 'precision', 'disabled'], emits: ['update:value'],
  setup(props, { emit, attrs }) { return () => h('input', { ...attrs, type: 'number', value: props.value, min: props.min, max: props.max, disabled: props.disabled, onInput: e => emit('update:value', e.target.value === '' ? null : Number(e.target.value)) }) },
})
export const NSelect = defineComponent({
  props: { value: null, options: Array, multiple: Boolean }, emits: ['update:value'],
  setup(props, { emit }) { return () => h('select', { ...(props.multiple ? {} : { value: props.value }), multiple: props.multiple, onChange: e => emit('update:value', props.multiple ? [...e.target.selectedOptions].map(o => o.value) : e.target.value) }, (props.options || []).map(o => h('option', { value: o.value, selected: props.multiple && Array.isArray(props.value) && props.value.includes(o.value) }, o.label))) },
})
export const NSwitch = wrapper()
export function useMessage() { return { success() {}, error(message) { globalThis.__botUiTestLastError = message }, warning() {} } }
export function apiFetch(...args) { return globalThis.__botUiTestApi(...args) }
export function useGroupStore() { return globalThis.__botUiTestGroupStore }
export function useAuthStore() { return globalThis.__botUiTestAuthStore || { isSuperAdmin: true } }
export function useRoute() { return globalThis.__botUiTestRoute || { name: 'lotteries-list' } }
export function useRouter() {
  const setRoute = path => {
    if (globalThis.__botUiTestRoute) globalThis.__botUiTestRoute.name = path.endsWith('/create') ? 'lotteries-create' : 'lotteries-list'
    return Promise.resolve()
  }
  return { push: setRoute, replace: setRoute }
}
